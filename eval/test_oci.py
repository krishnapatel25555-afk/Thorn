"""Only known, inspected public fixtures. Neither model calls nor held-out data in CI."""

import json
import sys
from pathlib import Path
from judge import Judge


def main():
    image = json.loads(Path(sys.argv[1]).read_text("utf-8"))["image"]
    judge = Judge(image)
    checks = [
        (
            "py",
            'import os\nprint(os.geteuid(), os.getegid(), int(next(x.split()[1] for x in open("/proc/self/status") if x.startswith("CapEff:")),16))\n',
            "",
            "65534 65534 0\n",
            "pass",
        ),
        ("py", "print(input()[::-1])\n", "abc\n", "cba\n", "pass"),
        ("js", "console.log(4)\n", "", "12\n", "wrong_output"),
        ("cpp", "int main( {\n", "", "", "compile"),
        ("rs", 'fn main(){ panic!("fixture") }\n', "", "", "runtime"),
        ("th", "while true:\n x=1\n", "", "", "timeout"),
        ("py", "print('x' * 70000)\n", "", "", "output_limit"),
    ]
    for lang, source, inp, want, expected in checks:
        status, detail = judge.check(lang, source, inp, want)
        if expected == "compile":
            ok = status in ("syntax", "type", "compile_other")
        else:
            ok = status == expected
        if not ok:
            raise SystemExit(
                f"OCI regression {lang}: expected {expected}, got {status}: {detail[:300]}"
            )
    print(f"Passed {len(checks)} independent OCI cases")


if __name__ == "__main__":
    main()
