#!/usr/bin/perl
# Rewrite the reference-count updates in a Thorn program's generated C (thorn emit-c), to price
# two ways of making counts safe to share between threads (docs/decisions/phase-3-concurrency.md):
#   perl rc-variants.pl atomic prog.c > prog-atomic.c   every update atomic, as Swift does
#   perl rc-variants.pl lean prog.c > prog-lean.c       Lean 4's scheme: a plain update while the count
#       is positive (the value belongs to one thread); otherwise, unless the value is immortal (-1), an
#       out-of-line atomic update of a shared count (kept negative)
# The single-threaded programs never take the shared path, so the lean variant measures its cost on
# code that does not share anything: one extra compare and a predictable branch per update.
use strict;
use warnings;
my $mode = shift @ARGV;
die "usage: rc-variants.pl atomic|lean prog.c\n" unless defined $mode && $mode =~ /^(atomic|lean)$/;
my $defs = "__attribute__((noinline, cold)) static void rt_cold_inc(int64_t *rc) { __atomic_fetch_sub(rc, 1, __ATOMIC_RELAXED); }\n"
         . "__attribute__((noinline, cold)) static bool rt_cold_dec(int64_t *rc) { return __atomic_add_fetch(rc, 1, __ATOMIC_ACQ_REL) == -1; }\n";
my $done = 0;
while (my $line = <>) {
    if ($mode eq 'atomic') {
        $line =~ s/\b([a-z])->rc\+\+/__atomic_fetch_add(&$1->rc, 1, __ATOMIC_RELAXED)/g;
        $line =~ s/--([a-z])->rc\b/__atomic_sub_fetch(&$1->rc, 1, __ATOMIC_ACQ_REL)/g;
        $line =~ s/\b([a-z])->rc--/__atomic_fetch_sub(&$1->rc, 1, __ATOMIC_ACQ_REL)/g;
        print $line;
        next;
    }
    if (!$done && $line =~ /^static /) {    # the first definition, after the includes
        print $defs;
        $done = 1;
    }
    $line =~ s/if \(s->rc > 0 && --s->rc == 0\) rt_free\(s\);/if (s->rc > 0 ? --s->rc == 0 : (s->rc != -1 && rt_cold_dec(&s->rc))) rt_free(s);/g;
    $line =~ s/if \(s->rc > 0\) s->rc\+\+;/if (s->rc > 0) s->rc++; else if (s->rc != -1) rt_cold_inc(&s->rc);/g;
    $line =~ s/if \(--([a-z])->rc == 0\)/if ($1->rc > 0 ? --$1->rc == 0 : ($1->rc != -1 && rt_cold_dec(&$1->rc)))/g;
    $line =~ s/if \(([a-z])\) \1->rc--;/if ($1) { if ($1->rc > 0) $1->rc--; else if ($1->rc != -1) rt_cold_dec(&$1->rc); }/g;
    $line =~ s/(?<!\) )\b([a-z])->rc\+\+;/if ($1->rc > 0) $1->rc++; else if ($1->rc != -1) rt_cold_inc(&$1->rc);/g;
    print $line;
}
