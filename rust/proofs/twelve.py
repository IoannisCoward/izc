"""Proves that the machine code of `twelve` in src/huffman.rs stays within its memory, for all inputs.

    pip install capstone z3-solver
    cargo rustc --release --lib -- --emit=obj && python proofs/twelve.py target/release/deps/izc-*.o

It runs every instruction on symbols, once from the start to the loop, and once around it from any state that the loop's invariant allows. What is
loaded, and what lanes hold, may be anything. An instruction that it does not know, or an access that it cannot prove, fails."""
import subprocess, sys
from capstone import CS_ARCH_X86, CS_MODE_64, Cs, x86
from z3 import And, BitVec, BitVecVal, Extract, Implies, LShR, Not, Solver, UGE, ULE, ULT, ZeroExt, simplify, unsat

LANES, FRAME = 12, 128 + 4096
WIDE = {f'{p}{r}': (f'r{r}', n) for r in ('ax', 'bx', 'cx', 'dx', 'si', 'di', 'bp', 'sp') for p, n in (('r', 64), ('e', 32))} | {f'r{i}{p}': (f'r{i}', n) for i in range(8, 16) for p, n in (('', 64), ('d', 32))}

def names(x): return {str(x)} if x.num_args() == 0 and not hasattr(x, 'as_long') else set().union(*map(names, x.children()))

class Proof:
    def __init__(self, table, group):
        self.table, self.group, self.fresh, self.checks = table, group, 0, 0
        self.n, self.out, self.book, self.lanes, self.sp = (BitVec(x, 64) for x in ('n', 'out', 'book', 'lanes', 'sp')); self.data = [BitVec(f'data{k}', 64) for k in range(LANES)]
        # What `twelve` asserts and its types say. No memory reaches the upper half of the addresses, and the stack is apart from the rest.
        top = 1 << 47; self.facts = [UGE(self.n, 1), ULT(self.n, 1 << 40)] + [ULT(x, top) for x in (self.out, self.book, self.lanes, self.sp, *self.data)] + [UGE(self.sp, 1 << 20)]
        self.room = BitVec('room', 64); self.areas = [(self.out, self.room, 'w'), (self.book, BitVecVal(2 * table, 64), 'r'), (self.lanes, BitVecVal(16 * LANES, 64), 'rw')] + [(d, 8 * self.n + 8, 'r') for d in self.data]
        self.reg = {r: BitVec(f'{r}_before', 64) for r, _ in WIDE.values()}; self.before = dict(self.reg)
        self.reg |= dict(rax=self.n, rcx=BitVecVal(table // 4, 64), rdx=self.lanes, rsi=self.book, rdi=self.out, rsp=self.sp); self.frame = {}; self.zero = None

    def any(self, bits=64): self.fresh += 1; return BitVec(f'any{self.fresh}', bits)
    def prove(self, claim, what):
        s = Solver(); s.add(*self.facts, Not(claim)); s.set('timeout', 20000); self.checks += 1
        assert s.check() == unsat, f'not proven: {what}'

    # Memory below the first stack pointer is ours, at constant places but for look-ups in the table's copy. All else has to be in an area.
    def access(self, address, size, how, what, value=None):
        place = simplify(address - self.sp)
        if hasattr(place, 'as_signed_long'):
            at = place.as_signed_long(); low = simplify(self.reg['rsp'] - self.sp).as_signed_long(); assert low <= at and at + size <= 0, f'outside of the frame: {what}'
            if how == 'w': assert not any(at < a + 8 and a < at + size and a != at for a in self.frame), what; self.frame[at] = value; return
            return self.frame.get(at) if size == 8 and at in self.frame else self.any(8 * size)
        # The area is the one whose start cancels out.
        base, bytes, may = next(a for a in [*self.areas, (self.sp - 16 - FRAME + 128, BitVecVal(2 * self.table, 64), 'r')] if not (names(a[0]) & names(simplify(address - a[0]))))
        assert how in may, what; self.prove(And(UGE(bytes, size), ULE(address - base, bytes - size)), what)
        if how == 'r':
            for k in range(2 * LANES):  # Where the lanes start is known.
                if simplify(address - self.lanes - 8 * k).eq(BitVecVal(0, 64)): return self.data[k] if k < LANES else self.any()
            return self.any(8 * size)
        if simplify(address - self.lanes).__class__.__name__ == 'BitVecNumRef': self.result[simplify(address - self.lanes).as_long() // 8] = value

    def value(self, i, o):
        if o.type == x86.X86_OP_IMM: return BitVecVal(o.imm, 64)
        if o.type == x86.X86_OP_REG:
            name = i.reg_name(o.reg)
            if name == 'ch': return Extract(15, 8, self.reg['rcx'])
            wide, bits = WIDE[name]; return self.reg[wide] if bits == 64 else Extract(31, 0, self.reg[wide])
        return self.access(self.address(i, o), o.size, 'r', f'{i.mnemonic} {i.op_str}')
    def address(self, i, o): m = o.mem; assert not m.segment; return (self.reg[WIDE[i.reg_name(m.base)][0]] if m.base else 0) + (self.reg[WIDE[i.reg_name(m.index)][0]] * m.scale if m.index else 0) + BitVecVal(m.disp, 64)
    def store(self, i, o, value):
        if o.type == x86.X86_OP_MEM: return self.access(self.address(i, o), o.size, 'w', f'{i.mnemonic} {i.op_str}', value)
        wide, bits = WIDE[i.reg_name(o.reg)]; self.reg[wide] = simplify(value if bits == 64 else ZeroExt(32, value))

    def step(self, i):
        op, o, v = i.mnemonic, i.operands, lambda k: self.value(i, o[k])
        if op in ('mov', 'movabs'): self.store(i, o[0], v(1))
        elif op == 'lea': self.store(i, o[0], self.address(i, o[1]))
        elif op == 'movzx': assert o[0].size == 4; self.store(i, o[0], ZeroExt(32 - 8 * o[1].size, v(1)))
        elif op in ('add', 'sub', 'and', 'or'):
            a, b = v(0), v(1); 
            if a.size() < 64: b = Extract(a.size() - 1, 0, b)
            if op == 'or' and o[0].type == x86.X86_OP_MEM: assert simplify(b).as_long() == 0; self.access(self.address(i, o[0]), o[0].size, 'r', 'or'); return  # It writes what is there.
            self.store(i, o[0], {'add': a + b, 'sub': a - b, 'and': a & b, 'or': a | b}[op])
        elif op == 'andn': self.store(i, o[0], ~v(1) & v(2))
        elif op == 'shr': self.store(i, o[0], LShR(v(0), v(1)))
        elif op == 'shrx': v(1); v(2); self.store(i, o[0], self.any())
        elif op == 'lzcnt': v(1); x = self.any(); self.facts.append(ULE(x, 64)); self.store(i, o[0], x)
        elif op == 'dec': x = v(0) - 1; self.store(i, o[0], x); self.zero = x == 0
        elif op == 'push': x = v(0); self.reg['rsp'] = simplify(self.reg['rsp'] - 8); self.access(self.reg['rsp'], 8, 'w', 'push', x)
        elif op == 'pop': x = self.access(self.reg['rsp'], 8, 'r', 'pop'); self.reg['rsp'] = simplify(self.reg['rsp'] + 8); self.store(i, o[0], x)
        elif op == 'rep movsq':  # From one area to the table's place in the frame, where nothing else is.
            bytes = simplify(8 * self.reg['rcx']).as_long(); at = simplify(self.reg['rdi'] - self.sp).as_signed_long(); low = simplify(self.reg['rsp'] - self.sp).as_signed_long()
            assert at == 128 - 16 - FRAME and bytes == 2 * self.table and low <= at and at + bytes <= -16 and not any(at < a + 8 and a < at + bytes for a in self.frame)
            assert self.reg['rsi'].eq(self.book); self.reg['rsi'] += bytes; self.reg['rdi'] += bytes; self.reg['rcx'] = BitVecVal(0, 64)
        elif op.startswith('nop') or op in ('data16 nop', 'cs nop'): pass
        else: raise AssertionError(f'unknown: {op} {i.op_str}')

    # At the loop's start: some groups are done and others left, the output is as far, and no lane has moved by more than eight bytes for each.
    def slot(self, k): return self.frame[8 * k - 16 - FRAME]
    def invariant(self, done, written): return [ULT(done, self.n), self.reg['rdi'] == self.out + written, self.slot(LANES) == self.n - done, self.slot(LANES + 1) == self.lanes] + [ULE(self.slot(k) - self.data[k], 8 * done) for k in range(LANES)]

    def run(self, code):
        loop = next(i for i in code if i.mnemonic == 'jne'); head = next(k for k, i in enumerate(code) if i.address == loop.operands[0].imm); back = code.index(loop); assert sum(i.mnemonic.startswith('j') for i in code) == 1
        for i in code[:head]: self.step(i)
        for claim in self.invariant(BitVecVal(0, 64), 0): self.prove(claim, 'the invariant at first')
        assert simplify(self.reg['rsp'] - self.sp).as_signed_long() == -16 - FRAME; saved = {a: self.frame[a] for a in (-8, -16)}
        # Any state of which it holds.
        done, written, moved = self.any(), self.any(), [self.any() for _ in range(LANES)]; self.facts += [ULT(done, self.n)] + [ULE(x, 8 * done) for x in moved]
        # Products are slow to reason about: `written` and `room` stand for a group's size times `done` and `n`, of which this is enough.
        fits = lambda written, room: And(ULE(written, room), UGE(room - written, self.group), ULT(room, 1 << 47)); self.prove(fits(self.group * done, self.group * self.n), 'products'); self.facts.append(fits(written, self.room))
        self.reg = {r: self.any() for r in self.reg} | {'rsp': self.reg['rsp'], 'rdi': self.out + written}
        self.frame = saved | {8 * k - 16 - FRAME: x for k, x in enumerate([d + x for d, x in zip(self.data, moved)] + [self.n - done, self.lanes])}
        for i in code[head:back]: self.step(i)
        for claim in self.invariant(done + 1, written + self.group): self.prove(Implies(Not(self.zero), claim), 'the invariant after a group')
        self.facts.append(self.zero); self.result = {}
        for i in code[back + 1:]: self.step(i)
        for k in range(LANES): self.prove(ULE(self.result[k] - self.data[k], 8 * self.n), 'where lanes end')
        assert sorted(self.result) == list(range(2 * LANES)) and all(self.reg[r].eq(self.before[r]) for r in ('rbx', 'rbp')) and simplify(self.reg['rsp'] - self.sp).as_long() == 0

md = Cs(CS_ARCH_X86, CS_MODE_64); md.detail = True; proven = []
for path in sys.argv[1:]:
    for line in subprocess.run(['objdump', '-h', path], capture_output=True, text=True, check=True).stdout.splitlines():
        part = line.split()
        if len(part) < 7 or not part[1].startswith('.text'): continue
        size, offset = int(part[2], 16), int(part[5], 16); text = open(path, 'rb').read()[offset:offset + size]
        # Between the only places where a frame of this size is taken and given back.
        take, give = b'\x48\x81\xec' + FRAME.to_bytes(4, 'little'), b'\x48\x81\xc4' + FRAME.to_bytes(4, 'little'); at = -1
        while (at := text.find(take, at + 1)) >= 0:
            start = at - 2; end = text.index(give, at) + 7 + 2; code = list(md.disasm(text[start:end], start)); assert code[0].mnemonic == code[1].mnemonic == 'push' and code[-1].mnemonic == 'pop' and code[-1].address + code[-1].size == end
            mask = next(i for i in code if i.mnemonic == 'mov' and i.op_str.startswith('r9, 0x')); table = (1 << 64) - (mask.operands[1].imm & (1 << 64) - 1); group = LANES * sum(i.mnemonic == 'add' and i.op_str == 'rdi, 0xc' for i in code)
            assert (table, group) in ((512, 72), (2048, 60)); p = Proof(table, group); p.run(code); proven.append(table); print(f'{table} entries: {len(code)} instructions, {p.checks} proofs')
assert sorted(set(proven)) == [512, 2048], 'both loops have to be there'
