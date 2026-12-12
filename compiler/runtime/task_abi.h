
/* Internal host interface, enabled only in task projects. No Thorn heap
   pointer escapes a thread. The owner retains the scalar closure context
   and input views until the last worker joins. */
#define THORN_TASKS 1
typedef ThornResult (*ThornJob)(const void *, ThornView);
ThornResult th_task_copy(bool, ThornView);
ThornResult th_task_invalid_text(void);
ThornResult th_task_map(const ThornView *, int64_t, int64_t, int64_t, int64_t,
                        ThornJob, const void *, ThornResult *);
ThornResult th_task_serve(int64_t, int64_t, int64_t, int64_t, ThornJob, const void *);
bool th_task_cancelled(void);
bool th_task_cancel(void);
bool th_task_drain(void);
int64_t th_task_worker(void);
bool th_task_wait(int64_t);
