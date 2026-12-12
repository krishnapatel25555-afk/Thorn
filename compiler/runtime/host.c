/* Compiler-owned synchronous OS primitives. No shell or background jobs. */
#include "thorn.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <errno.h>
#include <time.h>
#ifdef _WIN32
#include <winsock2.h>
#include <ws2tcpip.h>
#include <windows.h>
#else
#include <spawn.h>
#include <sys/wait.h>
#include <unistd.h>
#ifdef __APPLE__
#include <crt_externs.h>
#define TH_ENV (*_NSGetEnviron())
#else
extern char **environ;
#define TH_ENV environ
#endif
#endif

#ifdef _WIN32
int64_t th_host_unix_ms(void) {
    FILETIME ft;
    GetSystemTimeAsFileTime(&ft);
    ULARGE_INTEGER t;
    t.LowPart=ft.dwLowDateTime;
    t.HighPart=ft.dwHighDateTime;
    return (int64_t)(t.QuadPart/10000)-INT64_C(11644473600000);
}
int64_t th_host_steady_ms(void) { return (int64_t)GetTickCount64(); }
int64_t th_host_pause_ms(int64_t ms) {
    if (ms<0 || ms>86400000) return -1;
    Sleep((DWORD)ms);
    return 0;
}

/* A console can mask missing stdio inheritance. Preserve pipes and files
   too, and pass only these three handles, not unrelated inheritable ones. */
static HANDLE copy_stdio(DWORD which) {
    HANDLE original=GetStdHandle(which);
    if (!original || original==INVALID_HANDLE_VALUE) {
        SECURITY_ATTRIBUTES sa={sizeof sa,NULL,TRUE};
        HANDLE empty=CreateFileW(L"NUL",which==STD_INPUT_HANDLE?GENERIC_READ:GENERIC_WRITE,
                                FILE_SHARE_READ|FILE_SHARE_WRITE,&sa,OPEN_EXISTING,0,NULL);
        return empty==INVALID_HANDLE_VALUE?NULL:empty;
    }
    HANDLE process=GetCurrentProcess(),copy=NULL;
    return DuplicateHandle(process,original,process,&copy,0,TRUE,DUPLICATE_SAME_ACCESS)?copy:NULL;
}
static bool start_child(wchar_t *cmd,PROCESS_INFORMATION *proc) {
    STARTUPINFOEXW start={0};
    start.StartupInfo.cb=sizeof start;
    start.StartupInfo.dwFlags=STARTF_USESTDHANDLES;
    HANDLE streams[3]={copy_stdio(STD_INPUT_HANDLE),copy_stdio(STD_OUTPUT_HANDLE),
                       copy_stdio(STD_ERROR_HANDLE)};
    bool created=false;
    SIZE_T bytes=0;
    if (!streams[0] || !streams[1] || !streams[2]) goto done;
    start.StartupInfo.hStdInput=streams[0];
    start.StartupInfo.hStdOutput=streams[1];
    start.StartupInfo.hStdError=streams[2];
    InitializeProcThreadAttributeList(NULL,1,0,&bytes);
    if (!bytes || !(start.lpAttributeList=malloc(bytes))) goto done;
    if (InitializeProcThreadAttributeList(start.lpAttributeList,1,0,&bytes)) {
        if (UpdateProcThreadAttribute(start.lpAttributeList,0,PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
                                      streams,sizeof streams,NULL,NULL))
            created=CreateProcessW(NULL,cmd,NULL,NULL,TRUE,EXTENDED_STARTUPINFO_PRESENT,
                                   NULL,NULL,&start.StartupInfo,proc)!=0;
        DeleteProcThreadAttributeList(start.lpAttributeList);
    }
    free(start.lpAttributeList);
done:
    for(size_t i=0;i<3;i++) if(streams[i]) CloseHandle(streams[i]);
    return created;
}

/* Quote for the standard Windows C argv convention. Backslashes double
   before quotes and at the closing quote; spaces never join arguments. */
int64_t th_host_execute(ThornView v) {
    if (!v.len || !*v.data || v.len > 131072) return -1;
    int n=MultiByteToWideChar(CP_UTF8,MB_ERR_INVALID_CHARS,v.data,(int)v.len,NULL,0);
    if (n<=0 || n>=32767) return -1;
    wchar_t *args=calloc((size_t)n+2,sizeof *args);
    wchar_t *cmd=calloc((size_t)n*4+6,sizeof *cmd);
    int64_t status=-1;
    if (!args || !cmd || MultiByteToWideChar(CP_UTF8,MB_ERR_INVALID_CHARS,v.data,(int)v.len,args,n)!=n) goto done;
    size_t w=0;
    for(int at=0;at<=n;) {
        if (at) cmd[w++]=L' ';
        cmd[w++]=L'"';
        size_t slash=0;
        while(args[at]) {
            wchar_t c=args[at++];
            if (c==L'\\') { slash++; continue; }
            size_t count=c==L'"'?slash*2+1:slash;
            for(size_t i=0;i<count;++i) cmd[w++]=L'\\';
            slash=0; cmd[w++]=c;
        }
        for(size_t i=0;i<slash*2;++i) cmd[w++]=L'\\';
        cmd[w++]=L'"';
        ++at;
    }
    if(w>=32767) goto done;
    PROCESS_INFORMATION proc={0};
    if (!start_child(cmd,&proc)) goto done;
    DWORD code;
    if (WaitForSingleObject(proc.hProcess,INFINITE)==WAIT_OBJECT_0 &&
        GetExitCodeProcess(proc.hProcess,&code)) status=(int64_t)code;
    CloseHandle(proc.hThread);
    CloseHandle(proc.hProcess);
done:
    free(cmd); free(args);
    return status;
}
#else
static int64_t th_clock(clockid_t id) {
    struct timespec t;
    if (clock_gettime(id,&t) || t.tv_sec<0 || t.tv_sec>(INT64_MAX-999)/1000) return -1;
    return (int64_t)t.tv_sec*1000+t.tv_nsec/1000000;
}
int64_t th_host_unix_ms(void) { return th_clock(CLOCK_REALTIME); }
int64_t th_host_steady_ms(void) { return th_clock(CLOCK_MONOTONIC); }
int64_t th_host_pause_ms(int64_t ms) {
    if (ms<0 || ms>86400000) return -1;
    struct timespec t={.tv_sec=ms/1000,.tv_nsec=(ms%1000)*1000000};
    while(nanosleep(&t,&t)) if(errno!=EINTR) return -1;
    return 0;
}
int64_t th_host_execute(ThornView v) {
    if (!v.len || !*v.data || v.len>SIZE_MAX-1) return -1;
    char *copy=malloc(v.len+1);
    if (!copy) return -1;
    memcpy(copy,v.data,v.len); copy[v.len]=0;
    char *args[1025]={copy};
    size_t n=1;
    for (size_t i=0;i<v.len;++i) {
        if (copy[i]) continue;
        if (n>=1024) { free(copy); return -1; }
        args[n++]=copy+i+1;
    }
    pid_t pid;
    int err=posix_spawnp(&pid,args[0],NULL,NULL,args,TH_ENV);
    free(copy);
    if (err) return -1;
    int status;
    while(waitpid(pid,&status,0)<0) if(errno!=EINTR) return -1;
    if (WIFEXITED(status)) return WEXITSTATUS(status);
    if (WIFSIGNALED(status)) return 128+WTERMSIG(status);
    return -1;
}
#endif

/* One in-flight request, one loopback listener. No descriptors are exchanged
   with Thorn programs. Bodies are UTF-8; Content-Length is always in bytes. */
#ifdef _WIN32
typedef SOCKET Socket;
#define BAD INVALID_SOCKET
#define th_close closesocket
#define TH_MSG 0
typedef int ThSize;
static bool sockets_ready(void) {
    static bool ready;
    WSADATA w;
    return ready || (ready=WSAStartup(MAKEWORD(2,2),&w)==0);
}
#else
#include <sys/types.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <netdb.h>
#include <netinet/in.h>
#include <arpa/inet.h>
#include <fcntl.h>
#include <poll.h>
typedef int Socket;
typedef socklen_t ThSize;
#define BAD (-1)
#define th_close close
#ifdef MSG_NOSIGNAL
#define TH_MSG MSG_NOSIGNAL
#else
#define TH_MSG 0
#endif
static bool sockets_ready(void){ return true; }
#endif

static Socket listener=BAD, peer=BAD;
enum { HEADER_LIMIT=16384, BODY_LIMIT=1048576 };
static bool set_options(Socket s) {
#ifdef _WIN32
    DWORD t=4000;
#else
    if (fcntl(s,F_SETFD,FD_CLOEXEC)<0) return false;
    struct timeval t={4,0};
#ifdef SO_NOSIGPIPE
    int yes=1;
    if(setsockopt(s,SOL_SOCKET,SO_NOSIGPIPE,&yes,sizeof yes)) return false;
#endif
#endif
    return !setsockopt(s,SOL_SOCKET,SO_RCVTIMEO,(const char*)&t,sizeof t) &&
           !setsockopt(s,SOL_SOCKET,SO_SNDTIMEO,(const char*)&t,sizeof t);
}
static bool connect_one(Socket s,const struct sockaddr *dest,ThSize n) {
#ifdef _WIN32
    u_long nonblocking=1;
    if(ioctlsocket(s,FIONBIO,&nonblocking)) return false;
    if(connect(s,dest,n)) {
        if(WSAGetLastError()!=WSAEWOULDBLOCK) return false;
        fd_set wr,ex;
        FD_ZERO(&wr); FD_ZERO(&ex);
        FD_SET(s,&wr); FD_SET(s,&ex);
        struct timeval timeout={4,0};
        if(select(0,NULL,&wr,&ex,&timeout)<=0 || FD_ISSET(s,&ex)) return false;
    }
    nonblocking=0;
    if(ioctlsocket(s,FIONBIO,&nonblocking)) return false;
#else
    int flags=fcntl(s,F_GETFL,0);
    if(flags<0 || fcntl(s,F_SETFL,flags|O_NONBLOCK)<0) return false;
    if(connect(s,dest,n)) {
        struct pollfd p={s,POLLOUT,0};
        if(errno!=EINPROGRESS || poll(&p,1,4000)<=0) return false;
    }
    if(fcntl(s,F_SETFL,flags)<0) return false;
#endif
    int err=0;
    ThSize len=sizeof err;
    return !getsockopt(s,SOL_SOCKET,SO_ERROR,(char*)&err,&len) && !err;
}
static ThornResult problem(const char *msg) {
    return (ThornResult){false,msg,strlen(msg),NULL};
}
static void dispose_text(const char *data){free((void*)data);}
#ifdef THORN_TASKS
static bool task_io_ready(Socket, bool);
static bool transient(void);
#endif
static bool send_all(Socket s, ThornView data) {
    if (data.len > HEADER_LIMIT+BODY_LIMIT) return false;
    int64_t t=th_host_steady_ms();
    while(data.len){
#ifdef THORN_TASKS
        if (th_task_worker()) {
            if (!task_io_ready(s, true)) return false;
        } else
#endif
        if(th_host_steady_ms()-t>10000) return false;
        int n=(int)send(s,data.data,(int)data.len,TH_MSG);
#ifdef THORN_TASKS
        if (n<0 && th_task_worker() && transient()) continue;
#endif
        if(n<=0)return false;
        data.data+=n; data.len-=(size_t)n;
    }
    return true;
}
static bool key_match(const char *p,size_t n,const char *lower) {
    if(strlen(lower)!=n)return false;
    for(size_t i=0;i<n;i++){
        char c=p[i];
        if(c>='A'&&c<='Z')c+='a'-'A';
        if(c!=lower[i])return false;
    }
    return true;
}
/* Reject conflicting framing. An absent length on a response means read until
   the connection closes; on a request it means no body. */
static bool content_size(const char *data,size_t head,bool request,size_t *length){
    const char *end=data+head;
    if(memchr(data,0,head))return false;
    const char *p=strstr(data,"\r\n");
    if(!p||p==data)return false;
    /* A 304's Content-Length describes the selected representation, not
       the bytes following these headers. A 204 has no body either. */
    const char *space=memchr(data,' ',(size_t)(p-data));
    bool no_body=!request && space && p-space>=4 &&
        (p-space==4 || space[4]==' ') &&
        (!memcmp(space+1,"204",3) || !memcmp(space+1,"304",3));
    p+=2;
    bool found=false;
    size_t n=0;
    while(p<end-2){
        const char *eol=strstr(p,"\r\n");
        if(!eol||eol>end-2)return false;
        const char *colon=memchr(p,':',(size_t)(eol-p));
        if(!colon||colon==p)return false;
        for(const char *c=p;c<colon;c++)if(*c<33||*c>126)return false;
        size_t k=(size_t)(colon-p);
        if(key_match(p,k,"transfer-encoding")) return false;
        if(key_match(p,k,"content-length")) {
            if(found)return false;
            found=true;
            const char *q=colon+1;
            while(q<eol&&(*q==' '||*q=='\t'))q++;
            if(q==eol||*q<'0'||*q>'9')return false;
            while(q<eol&&*q>='0'&&*q<='9'){
                n=n*10+(size_t)(*q++-'0');
                if(n>BODY_LIMIT)return false;
            }
            while(q<eol&&(*q==' '||*q=='\t'))q++;
            if(q!=eol)return false;
        }
        p=eol+2;
    }
    *length=no_body?head:(found||request)?head+n:SIZE_MAX;
    return true;
}
static ThornResult receive_http(Socket s,bool request){
    size_t cap=4096,len=0,head=0,needed=SIZE_MAX;
    char *data=malloc(cap+1);
    if(!data)return problem("HTTP allocation failed");
    int64_t start=th_host_steady_ms();
    for(;;){
#ifdef THORN_TASKS
        if (th_task_worker()) {
            if (!task_io_ready(s, false)) break;
        } else
#endif
        if(th_host_steady_ms()-start>10000)break;
        if(len==cap){
            size_t max=HEADER_LIMIT+BODY_LIMIT+1;
            if(cap==max)break;
            cap=cap*2>max?max:cap*2;
            char *more=realloc(data,cap+1);
            if(!more)break;
            data=more;
        }
        int n=(int)recv(s,data+len,(int)(cap-len),0);
#ifdef THORN_TASKS
        if (n<0 && th_task_worker() && transient()) continue;
#endif
        if(n<=0){
            if(!n&&head&&!request&&needed==SIZE_MAX)
                return (ThornResult){true,data,len,dispose_text};
            break;
        }
        size_t prev=len;
        len+=(size_t)n;
        data[len]=0;
        if(!head){
            size_t i=prev>3?prev-3:0;
            for(;i+4<=len;i++)if(!memcmp(data+i,"\r\n\r\n",4)){head=i+4;break;}
            if(!head){if(len>=HEADER_LIMIT)break;continue;}
            if(head>HEADER_LIMIT||!content_size(data,head,request,&needed))break;
        }
        if(len>needed||len-head>BODY_LIMIT)break;
        if(len==needed)return (ThornResult){true,data,len,dispose_text};
    }
    free(data);
    return problem("incomplete, oversized or unsupported HTTP message");
}
int64_t th_host_listen(int64_t port){
    if(port<0||port>65535||listener!=BAD||!sockets_ready())return -1;
    Socket s=socket(AF_INET,SOCK_STREAM,0);
    if(s==BAD)return -1;
#ifndef _WIN32
    if(fcntl(s,F_SETFD,FD_CLOEXEC)<0){ th_close(s); return -1; }
#endif
    struct sockaddr_in address={0};
    address.sin_family=AF_INET;
    address.sin_addr.s_addr=htonl(INADDR_LOOPBACK);
    address.sin_port=htons((uint16_t)port);
    ThSize n=sizeof address;
    if(bind(s,(struct sockaddr*)&address,n)||listen(s,16)||getsockname(s,(struct sockaddr*)&address,&n)){
        th_close(s);
        return -1;
    }
    listener=s;
    return ntohs(address.sin_port);
}
ThornResult th_host_accept(void){
    if(listener==BAD||peer!=BAD)return problem("no idle HTTP listener");
    peer=accept(listener,NULL,NULL);
    if(peer==BAD)return problem("HTTP accept failed");
    if(!set_options(peer)){th_close(peer);peer=BAD;return problem("socket setup failed");}
    return receive_http(peer,true);
}
int64_t th_host_respond(ThornView data){
    if(peer==BAD)return -1;
    bool ok=send_all(peer,data);
    th_close(peer);peer=BAD;
    return ok?0:-1;
}
int64_t th_host_stop(void){
    if(peer!=BAD){th_close(peer);peer=BAD;}
    if(listener!=BAD){th_close(listener);listener=BAD;}
    return 0;
}
ThornResult th_host_exchange(ThornView host,int64_t port,ThornView wire){
    if(!host.len||host.len>253||memchr(host.data,0,host.len)||port<1||port>65535||!sockets_ready())
        return problem("invalid HTTP endpoint");
    char name[254],service[8];
    memcpy(name,host.data,host.len); name[host.len]=0;
    snprintf(service,sizeof service,"%d",(int)port);
    struct addrinfo hints={0},*addresses=NULL;
    hints.ai_socktype=SOCK_STREAM;
    if(getaddrinfo(name,service,&hints,&addresses))return problem("HTTP host not found");
    Socket s=BAD;
    for(struct addrinfo *a=addresses;a;a=a->ai_next){
        s=socket(a->ai_family,a->ai_socktype,a->ai_protocol);
        if(s==BAD)continue;
        if (set_options(s)&&connect_one(s,a->ai_addr,(ThSize)a->ai_addrlen))break;
        th_close(s);s=BAD;
    }
    freeaddrinfo(addresses);
    if(s==BAD)return problem("HTTP connection failed");
    ThornResult result=send_all(s,wire)?receive_http(s,false):problem("HTTP send failed");
    th_close(s);
    return result;
}
