/* Linux-only observation helper. cc wrappers pass all phase arguments through to GNU cc;
   --debug changes only -O2 into -O0 -g, --serial serializes the ordinary GCC invocations.
   --time uses fork from a small native parent, not Python. --tree is a separate 2ms sample
   of RSS sums (shared pages can count twice; peaks can be missed). */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

static void fail(const char *s) { perror(s); exit(126); }
static long long now(void) {
    struct timespec t;
    if (clock_gettime(CLOCK_MONOTONIC, &t)) fail("clock");
    return (long long)t.tv_sec * 1000000000 + t.tv_nsec;
}
#include <dirent.h>
static long rss(pid_t group) {
    DIR *d=opendir("/proc"); if(!d) fail("opendir");
    struct dirent *entry; long kb=0;
    while((entry=readdir(d))) {
        pid_t c=atoi(entry->d_name);
        if(c<=0||getpgid(c)!=group)continue;
        char path[128]; long pages=0;
        snprintf(path,sizeof path,"/proc/%d/statm",c);
        FILE *f=fopen(path,"r");
        if (!f) continue;
        if (fscanf(f,"%*d%ld",&pages)!=1) pages=0;
        fclose(f);
        kb+=pages*(sysconf(_SC_PAGESIZE)/1024);
    }
    closedir(d); return kb;
}
static const char *leaf(const char *s) {
    const char *q=strrchr(s,'/'); return q?q+1:s;
}
static int measure(char **cmd,const char *label,int tree,int mode) {
    struct rusage u={0}; int status;
    long long start=now();
    pid_t p=fork();
    if (!p) { if (tree && setpgid(0,0)) _exit(125); execvp(*cmd,cmd); _exit(127); }
    if (p<0) fail("fork");
    long peak=0,samples=0;
    for (;;) {
        if (tree) { long n=rss(p); samples++; if (n>peak) peak=n; }
        pid_t r=wait4(p,&status,tree?WNOHANG:0,&u);
        if (r==p) break;
        if (r<0) { if (errno==EINTR) continue; fail("wait4"); }
        usleep(2000);
    }
    long long end=now();
    int rc=WIFEXITED(status)?WEXITSTATUS(status):128+WTERMSIG(status);
    if (!mode) {
        fprintf(stderr,"\nMETER %lld %lld %ld %ld %ld %ld %ld\n",start,end,u.ru_maxrss,peak,samples,
             u.ru_utime.tv_sec*1000000+u.ru_utime.tv_usec,u.ru_stime.tv_sec*1000000+u.ru_stime.tv_usec);
    } else {
        const char *unit="other";
        for (int i=0;cmd[i];i++) {
            const char *f=leaf(cmd[i]); size_t n=strlen(f);
            if (!strcmp(f,"thorn_rt.h")) unit="runtime";
            if (!strcmp(f,"c-header")) unit="pch";
            if (!strcmp(f,"--version")) unit="version";
            if (n>=2 && !strcmp(f+n-2,".c")) {
                unit=(n>=4 && !strcmp(f+n-4,".b.c")) ? "helper" :
                     !strcmp(f,"host.c") ? "host" : !strcmp(f,"bridge.c") ? "bridge" : "program";
            }
        }
        int fd=open(getenv("TRACE"),O_CREAT|O_APPEND|O_WRONLY,0600);
        if (fd<0) fail("trace");
        dprintf(fd,"%s %s %lld %lld %ld %d\n",label,unit,start,end,u.ru_maxrss,rc);
        close(fd);
    }
    return rc;
}
int main(int ac,char **av) {
    if (ac<2) return 2;
    if (!strcmp(av[1],"--time")||!strcmp(av[1],"--tree"))
        return measure(av+2,"",!strcmp(av[1],"--tree"),0);
    if (!strcmp(av[1],"--trace")||!strcmp(av[1],"--debug")||!strcmp(av[1],"--serial")) {
        int tracing=!strcmp(av[1],"--trace"), debug=!strcmp(av[1],"--debug");
        if (!strcmp(av[1],"--serial")) {
            int fd=open(getenv("SERIAL_LOCK"),O_RDWR|O_CREAT,0600);
            if (fd<0||flock(fd,LOCK_EX)) fail("serialize");
        }
        char *args[ac+6]; size_t j=0;
        args[j++]="gcc";
        if (tracing) { args[j++]="-wrapper"; args[j++]=av[0]; }
        for (int i=2;i<ac;i++) {
            if (debug && !strcmp(av[i],"-O2")) { args[j++]="-O0"; args[j++]="-g"; }
            else args[j++]=av[i];
        }
        args[j]=NULL;
        if (tracing) return measure(args,"driver",0,1);
        execvp(*args,args); fail("exec gcc");
    }
    /* GCC -wrapper passes cc1/as/collect2 as argv[1]. */
    return measure(av+1,leaf(av[1]),0,1);
}
