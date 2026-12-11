import sys


def main():
    labels = {}
    code = []
    for line in sys.stdin.read().splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        if line.endswith(":"):
            labels[line[:-1]] = len(code)
            continue
        op, _, arg = line.partition(" ")
        code.append((op, arg))
    prog = []
    for op, arg in code:
        if op == "push":
            arg = int(arg)
        elif op in ("load", "store"):
            arg = int(arg[1:])
        elif op in ("jmp", "jz", "jnz", "call"):
            arg = labels[arg]
        prog.append((op, arg))

    stack, regs, calls, out = [], [0] * 16, [], []
    pc = steps = 0
    n = len(prog)
    while pc < n:
        op, arg = prog[pc]
        pc += 1
        steps += 1
        if op == "push":
            stack.append(arg)
        elif op == "load":
            stack.append(regs[arg])
        elif op == "store":
            regs[arg] = stack.pop()
        elif op == "add":
            b = stack.pop()
            stack[-1] += b
        elif op == "sub":
            b = stack.pop()
            stack[-1] -= b
        elif op == "mul":
            b = stack.pop()
            stack[-1] *= b
        elif op == "div":
            b = stack.pop()
            stack[-1] //= b
        elif op == "mod":
            b = stack.pop()
            stack[-1] %= b
        elif op == "lt":
            b = stack.pop()
            stack[-1] = int(stack[-1] < b)
        elif op == "gt":
            b = stack.pop()
            stack[-1] = int(stack[-1] > b)
        elif op == "eq":
            b = stack.pop()
            stack[-1] = int(stack[-1] == b)
        elif op == "jmp":
            pc = arg
        elif op == "jz":
            if stack.pop() == 0:
                pc = arg
        elif op == "jnz":
            if stack.pop() != 0:
                pc = arg
        elif op == "dup":
            stack.append(stack[-1])
        elif op == "swap":
            stack[-1], stack[-2] = stack[-2], stack[-1]
        elif op == "over":
            stack.append(stack[-2])
        elif op == "pop":
            stack.pop()
        elif op == "call":
            calls.append(pc)
            pc = arg
        elif op == "ret":
            pc = calls.pop()
        elif op == "print":
            out.append(str(stack.pop()))
        elif op == "halt":
            break
        else:
            raise ValueError(op)
    out.append(f"steps {steps}")
    print("\n".join(out))


main()
