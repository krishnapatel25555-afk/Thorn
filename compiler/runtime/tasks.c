
/* Appended to host.c only for a program with checked worker operations.
   The caller owns this scope, all inputs and all join handles until close().
   Workers own the messages they remove from the FIFO. */
#include <stdatomic.h>

#ifdef _WIN32
#include <process.h>
typedef HANDLE Thread;
typedef SRWLOCK Lock;
typedef CONDITION_VARIABLE Cond;
#define WORKER unsigned __stdcall
#define DONE 0
static void lock(Lock *m) { AcquireSRWLockExclusive(m); }
static void unlock(Lock *m) { ReleaseSRWLockExclusive(m); }
static void notify(Cond *c) { WakeConditionVariable(c); }
static void broadcast(Cond *c) { WakeAllConditionVariable(c); }
static void wait_for(Cond *c, Lock *m) {
    if (!SleepConditionVariableSRW(c, m, INFINITE, 0)) abort();
}
#else
#include <pthread.h>
typedef pthread_t Thread;
typedef pthread_mutex_t Lock;
typedef pthread_cond_t Cond;
#define WORKER void *
#define DONE NULL
static void lock(Lock *m) { if (pthread_mutex_lock(m)) abort(); }
static void unlock(Lock *m) { if (pthread_mutex_unlock(m)) abort(); }
static void notify(Cond *c) { if (pthread_cond_signal(c)) abort(); }
static void broadcast(Cond *c) { if (pthread_cond_broadcast(c)) abort(); }
static void wait_for(Cond *c, Lock *m) { if (pthread_cond_wait(c, m)) abort(); }
#endif

enum { MAX_WORKERS = 64, MAX_QUEUE = 4096 };
typedef struct {
    int64_t id, deadline;
    Socket socket;
} Item;
typedef struct Group Group;
typedef struct {
    Group *group;
    int64_t number, deadline;
    Thread thread;
} Worker;
typedef enum { FINISHED, EXPIRED, CANCELLED, INVALID, FAILED, OUTCOMES } Outcome;

#ifdef _WIN32
enum { REJECTED_SOCKETS = 32, REJECT_GRACE_MS = 100 };
typedef struct {
    Socket socket;
    int64_t until;
} Rejected;
typedef struct {
    Rejected entries[REJECTED_SOCKETS];
    unsigned count;
} Rejections;

#endif

struct Group {
    Lock mutex;
#ifdef _WIN32
    Rejections replies;
#endif
    Cond ready, space;
    Worker workers[MAX_WORKERS];
    int started;
    Item *queue;
    int cap, head, count, active, peak_active, peak_queue;
    bool closed, server;
    atomic_bool cancel, drain;
    ThornJob run;
    const void *context;
    const ThornView *input;
    ThornResult *output;
    ThornResult cause;
    int64_t outcomes[OUTCOMES];
};
static _Thread_local Worker *current;

static const char invalid_text[] = "invalid UTF-8";
ThornResult th_task_invalid_text(void) { return problem(invalid_text); }
ThornResult th_task_copy(bool ok, ThornView view) {
    char *copy = malloc(view.len ? view.len : 1);
    if (!copy) return problem("task could not allocate result");
    if (view.len) memcpy(copy, view.data, view.len);
    return (ThornResult){ok, copy, view.len, dispose_text};
}
static void drop_text(ThornResult r) { if (r.release) r.release(r.data); }
static int64_t after_ms(int64_t ms) {
    int64_t now = th_host_steady_ms();
    if (now < 0 || ms > INT64_MAX - now) return -1;
    return ms ? now + ms : 0;
}
static bool expired(int64_t deadline) {
    if (!deadline) return false;
    int64_t now = th_host_steady_ms();
    return now < 0 || now >= deadline;
}

/* SIGTERM/SIGINT are scoped to one POSIX serving call. The signal handler
   touches only a lock-free atomic; normal code does all I/O and cleanup. */
#ifndef _WIN32
#include <signal.h>
_Static_assert(ATOMIC_INT_LOCK_FREE == 2, "service requires lock-free int signals");
static atomic_int signals;
typedef struct { struct sigaction term, interrupt; } Signals;
static void request_stop(int sig) {
    (void)sig;
    int zero = 0;
    if (!atomic_compare_exchange_strong(&signals, &zero, 1)) atomic_store(&signals, 2);
}
static bool install_signals(Signals *old) {
    struct sigaction action = {0};
    action.sa_handler = request_stop;
    sigemptyset(&action.sa_mask);
    atomic_store(&signals, 0);
    if (sigaction(SIGTERM, &action, &old->term)) return false;
    if (!sigaction(SIGINT, &action, &old->interrupt)) return true;
    sigaction(SIGTERM, &old->term, NULL);
    return false;
}
static void restore_signals(Signals *old) {
    sigaction(SIGINT, &old->interrupt, NULL);
    sigaction(SIGTERM, &old->term, NULL);
}
static int stop_level(void) { return atomic_load(&signals); }
#else
/* Windows service control is explicit: a finite limit or a handler
   requesting drain/cancel. Never take over the application's console. */
typedef int Signals;
static bool install_signals(Signals *old) { (void)old; return true; }
static void restore_signals(Signals *old) { (void)old; }
static int stop_level(void) { return 0; }
#endif
static bool draining(Group *g) {
    return atomic_load(&g->drain) || (g->server && stop_level() >= 1);
}
static bool stopping(Group *g) {
    return atomic_load(&g->cancel) || (g->server && stop_level() >= 2);
}
bool th_task_cancelled(void) {
    return current && (stopping(current->group) || expired(current->deadline));
}
bool th_task_cancel(void) {
    if (!current) return false;
    Group *g = current->group;
    lock(&g->mutex);
    atomic_store(&g->cancel, true);
    broadcast(&g->space);
    unlock(&g->mutex);
    return true;
}
bool th_task_drain(void) {
    if (!current || !current->group->server) return false;
    atomic_store(&current->group->drain, true);
    return true;
}
int64_t th_task_worker(void) { return current ? current->number : 0; }
bool th_task_wait(int64_t ms) {
    if (!current || ms < 0 || ms > 86400000) return false;
    int64_t end = after_ms(ms);
    if (end < 0) return false;
    while (!th_task_cancelled()) {
        int64_t now = th_host_steady_ms();
        if (now < 0) return false;
        if (now >= end) return true;
        if (th_host_pause_ms(end - now > 10 ? 10 : end - now)) return false;
    }
    return false;
}

/* On first failure wake a blocked producer, then join before releasing
   any results. Only the winning error transfers to the owner. */
static void fail_map(Group *g, ThornResult why) {
    lock(&g->mutex);
    if (!atomic_exchange(&g->cancel, true)) {
        g->cause = why;
        why.release = NULL;
    }
    broadcast(&g->space);
    unlock(&g->mutex);
    drop_text(why);
}

static Outcome process_map(Group *g, Item item) {
    if (stopping(g)) return CANCELLED;
    if (!expired(item.deadline)) {
        ThornResult result = g->run(g->context, g->input[item.id]);
        if (!expired(item.deadline)) {
            if (!result.ok) {
                fail_map(g, result);
                return FAILED;
            }
            g->output[item.id] = result;
            return FINISHED;
        }
        drop_text(result);
    }
    fail_map(g, problem("task scope deadline expired"));
    return EXPIRED;
}

static Outcome process_http(Group *g, Item item);
static WORKER work(void *arg) {
    current = arg;
    Group *g = current->group;
    lock(&g->mutex);
    for (;;) {
        while (!g->count && !g->closed) wait_for(&g->ready, &g->mutex);
        if (!g->count) break;
        Item item = g->queue[g->head];
        g->head = (g->head + 1) % g->cap;
        g->count--;
        if (++g->active > g->peak_active) g->peak_active = g->active;
        notify(&g->space);
        unlock(&g->mutex);

        current->deadline = item.deadline;
        Outcome outcome = g->server ? process_http(g, item) : process_map(g, item);

        lock(&g->mutex);
        g->outcomes[outcome]++;
        g->active--;
    }
    unlock(&g->mutex);
    current = NULL;
    return DONE;
}

static void finish_group(Group *g) {
    lock(&g->mutex);
    g->closed = true;
    broadcast(&g->ready);
    unlock(&g->mutex);
    for (int i = 0; i < g->started; i++) {
#ifdef _WIN32
        if (WaitForSingleObject(g->workers[i].thread, INFINITE) != WAIT_OBJECT_0) abort();
        CloseHandle(g->workers[i].thread);
#else
        if (pthread_join(g->workers[i].thread, NULL)) abort();
#endif
    }
#ifndef _WIN32
    pthread_cond_destroy(&g->space);
    pthread_cond_destroy(&g->ready);
    pthread_mutex_destroy(&g->mutex);
#endif
    free(g->queue);
}

static const char *start_group(Group *g, int64_t n, int64_t cap, int64_t timeout) {
    if (n < 1 || n > MAX_WORKERS) return "workers must be between 1 and 64";
    if (cap < 1 || cap > MAX_QUEUE) return "queue capacity must be between 1 and 4096";
    if (timeout < 0 || timeout > 86400000) return "timeout must be between 0 and 86400000 ms";
    g->cap = (int)cap;
    g->queue = calloc((size_t)cap, sizeof(Item));
    if (!g->queue) return "task queue allocation failed";
    atomic_init(&g->cancel, false);
    atomic_init(&g->drain, false);
#ifdef _WIN32
    InitializeSRWLock(&g->mutex);
    InitializeConditionVariable(&g->ready);
    InitializeConditionVariable(&g->space);
#else
    if (pthread_mutex_init(&g->mutex, NULL)) goto fail;
    if (pthread_cond_init(&g->ready, NULL)) goto fail_mutex;
    if (pthread_cond_init(&g->space, NULL)) goto fail_ready;
#endif
    for (int i = 0; i < n; i++) {
        Worker *w = &g->workers[i];
        w->group = g;
        w->number = i + 1;
#ifdef _WIN32
        w->thread = (HANDLE)_beginthreadex(NULL, 0, work, w, 0, NULL);
        bool failed = !w->thread;
#else
        bool failed = pthread_create(&w->thread, NULL, work, w) != 0;
#endif
        if (failed) {
            finish_group(g);
            return "cannot start all task workers";
        }
        g->started++;
    }
    return NULL;
#ifndef _WIN32
fail_ready:
    pthread_cond_destroy(&g->ready);
fail_mutex:
    pthread_mutex_destroy(&g->mutex);
fail:
    free(g->queue);
    return "cannot initialize task synchronization";
#endif
}

/* Maps wait for space. A server instead reports overload, without reading
   another request into memory. No worker ever waits for another worker. */
static bool submit(Group *g, Item item) {
    lock(&g->mutex);
    while (!g->server && g->count == g->cap && !stopping(g))
        wait_for(&g->space, &g->mutex);
    bool accept = g->count < g->cap && !stopping(g) && !draining(g);
    if (accept) {
        g->queue[(g->head + g->count) % g->cap] = item;
        if (++g->count > g->peak_queue) g->peak_queue = g->count;
        notify(&g->ready);
    }
    unlock(&g->mutex);
    return accept;
}

ThornResult th_task_map(const ThornView *in, int64_t n, int64_t workers,
                        int64_t queue, int64_t ms, ThornJob job,
                        const void *ctx, ThornResult *out) {
    Group g = {.run=job, .context=ctx, .input=in, .output=out};
    if (ms < 0 || ms > 86400000) return problem("timeout must be between 0 and 86400000 ms");
    int64_t end = after_ms(ms);
    if (end < 0) return problem("task clock unavailable");
    const char *err = start_group(&g, workers, queue, ms);
    if (err) return problem(err);
    for (int64_t i = 0; i < n; i++) {
        if (!submit(&g, (Item){i, end, BAD})) break;
    }
    finish_group(&g);
    if (!stopping(&g)) return (ThornResult){.ok=true};
    for (int64_t i = 0; i < n; i++) drop_text(out[i]);
    return g.cause.data ? g.cause : problem("task scope cancelled");
}


/* The owner accepts only on the existing IPv4 loopback listener. Workers
   exclusively own their socket from dequeue until close. All task I/O is
   nonblocking, including the overload response in the accepting thread. */
#ifdef _WIN32
static bool nonblocking(Socket s) {
    u_long mode = 1;
    return ioctlsocket(s, FIONBIO, &mode) == 0;
}
static bool transient(void) {
    int e = WSAGetLastError();
    return e == WSAEWOULDBLOCK || e == WSAEINTR;
}
static int ready(Socket s, bool write_side) {
    fd_set set;
    FD_ZERO(&set);
    FD_SET(s, &set);
    struct timeval t = {0, 25000};
    int r = select(0, write_side ? NULL : &set, write_side ? &set : NULL, NULL, &t);
    return r < 0 && transient() ? 0 : r;
}
#else
static bool nonblocking(Socket s) {
    int flags = fcntl(s, F_GETFL, 0);
    return flags >= 0 && fcntl(s, F_SETFL, flags | O_NONBLOCK) == 0;
}
static bool transient(void) {
    return errno == EAGAIN || errno == EWOULDBLOCK || errno == EINTR;
}
static int ready(Socket s, bool write_side) {
    struct pollfd p = {s, write_side ? POLLOUT : POLLIN, 0};
    int r = poll(&p, 1, 25);
    return r < 0 && transient() ? 0 : r;
}
#endif

static bool task_io_ready(Socket s, bool write_side) {
    if (!current) return true; /* original synchronous path */
    while (!th_task_cancelled()) {
        int r = ready(s, write_side);
        if (r) return r > 0 && !th_task_cancelled();
    }
    return false;
}

/* Short, best-effort replies. Never wait for another client before
   shedding work, and never send another status after a partial write. */
static void reject(Socket s, int status) {
    const char *reason = status == 400 ? "400 Bad Request" :
                         status == 500 ? "500 Internal Server Error" :
                         status == 504 ? "504 Gateway Timeout" :
                                         "503 Service Unavailable";
    char reply[144];
    int n = snprintf(reply, sizeof reply,
        "HTTP/1.0 %s\r\nContent-Length: 0\r\nConnection: close\r\n\r\n", reason);
    if (n > 0 && (size_t)n < sizeof reply)
        (void)send(s, reply, n, TH_MSG);
}

#ifdef _WIN32
/* Winsock can reset a freshly rejected connection if the client is still
   writing. Keep a small, bounded set of write-half-closed connections alive
   briefly so the status can arrive. The accept loop never waits for a
   rejected client and doesn't retain its request. */
static void reap_rejected(Rejections *r) {
    int64_t now = th_host_steady_ms();
    for (unsigned i = 0; i < r->count;) {
        Rejected item = r->entries[i];
        char discard[4096];
        int got = recv(item.socket, discard, sizeof discard, 0);
        if (!got || (got < 0 && !transient()) || now >= item.until) {
            th_close(item.socket);
            r->entries[i] = r->entries[--r->count];
        } else {
            i++;
        }
    }
}

static void defer_rejected_close(Group *g, Socket s) {
    if (shutdown(s, SD_SEND) == 0) {
        lock(&g->mutex);
        Rejections *r = &g->replies;
        if (r->count < REJECTED_SOCKETS) {
            r->entries[r->count++] = (Rejected){s, after_ms(REJECT_GRACE_MS)};
            unlock(&g->mutex);
            return;
        }
        unlock(&g->mutex);
    }
    th_close(s);
}
#endif

static Outcome process_http(Group *g, Item item) {
    Socket s = item.socket;
    ThornResult request = {0}, reply = {0};
    if (!th_task_cancelled()) request = receive_http(s, true);
    if (request.ok && !th_task_cancelled())
        reply = g->run(g->context, (ThornView){request.data, request.len});
    Outcome outcome;
    int rejection = 0;
    if (stopping(g)) {
        rejection = 503;
        outcome = CANCELLED;
    } else if (expired(item.deadline)) {
        rejection = 504;
        outcome = EXPIRED;
    } else if (!request.ok || (!reply.ok && reply.data == invalid_text)) {
        rejection = 400;
        outcome = INVALID;
    } else if (!reply.ok) {
        rejection = 500;
        outcome = FAILED;
    } else if (send_all(s, (ThornView){reply.data, reply.len})) {
        outcome = FINISHED;
    } else {
        outcome = stopping(g) ? CANCELLED : expired(item.deadline) ? EXPIRED : FAILED;
    }
    drop_text(reply);
    drop_text(request);
    if (rejection) reject(s, rejection);
#ifdef _WIN32
    if (rejection) defer_rejected_close(g, s);
    else
#endif
    th_close(s);
    return outcome;
}

ThornResult th_task_serve(int64_t limit, int64_t workers, int64_t queue,
                          int64_t ms, ThornJob job, const void *ctx) {
    if (listener == BAD || peer != BAD) return problem("serve requires an idle HTTP listener");
    Group g = {.server=true, .run=job, .context=ctx};
    const char *err = NULL;
    if (limit < 0) err = "HTTP connection limit must be nonnegative";
    else if (ms < 1 || ms > 86400000) err = "HTTP timeout must be between 1 and 86400000 ms";
    else if (!nonblocking(listener)) err = "cannot configure HTTP listener";
    else err = start_group(&g, workers, queue, ms);
    if (err) {
        th_host_stop();
        return problem(err);
    }
    Signals old;
    if (!install_signals(&old)) {
        th_host_stop();
        finish_group(&g);
        return problem("cannot install HTTP stop handlers");
    }
    int64_t accepted = 0, rejected = 0;
    while (accepted < (limit ? limit : INT64_MAX) && !stopping(&g) && !draining(&g)) {
#ifdef _WIN32
        lock(&g.mutex);
        if (g.replies.count) reap_rejected(&g.replies);
        unlock(&g.mutex);
#endif
        int r = ready(listener, false);
        if (r < 0) { err = "cannot wait for HTTP connections"; break; }
        if (!r || stopping(&g) || draining(&g)) continue;
        Socket s = accept(listener, NULL, NULL);
        if (s == BAD) {
            if (transient()) continue;
            err = "HTTP accept failed";
            break;
        }
        int64_t end = after_ms(ms);
        if (end < 0 || !set_options(s) || !nonblocking(s)) {
            th_close(s);
            err = "cannot configure HTTP request deadline";
            break;
        }
        accepted++;
        if (!submit(&g, (Item){accepted, end, s})) {
            reject(s, 503);
#ifdef _WIN32
            defer_rejected_close(&g, s);
#else
            th_close(s);
#endif
            rejected++;
        }
    }
    th_host_stop();
    finish_group(&g);
#ifdef _WIN32
    while (g.replies.count) {
        reap_rejected(&g.replies);
        if (g.replies.count) Sleep(1);
    }
#endif
    restore_signals(&old);
    if (err) return problem(err);
    char summary[512];
    int n = snprintf(summary, sizeof summary,
        "accepted=%lld rejected=%lld completed=%lld expired=%lld cancelled=%lld "
        "invalid=%lld failed=%lld peak_active=%d peak_queue=%d",
        (long long)accepted, (long long)rejected, (long long)g.outcomes[FINISHED],
        (long long)g.outcomes[EXPIRED], (long long)g.outcomes[CANCELLED],
        (long long)g.outcomes[INVALID], (long long)g.outcomes[FAILED],
        g.peak_active, g.peak_queue);
    if (n < 0 || (size_t)n >= sizeof summary) return problem("cannot report service counters");
    return th_task_copy(true, (ThornView){summary, (size_t)n});
}
