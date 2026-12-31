"""Proves that the machine code of `twelve` in src/huffman.rs stays within its memory, for all inputs, on x86-64 and ARM.

    pip install capstone z3-solver
    cargo rustc --release --lib [--target aarch64-unknown-linux-gnu] -- --emit=obj && python proofs/twelve.py target/[*/]release/deps/izc-*.o

It runs every instruction on symbols, once from the start to the loop, and once around it from any state that the loop's invariant allows. What is
loaded, and what lanes hold, may be anything. An instruction that it does not know, or an access that it cannot prove, fails."""
import subprocess, sys
from capstone import CS_ARCH_ARM64, CS_ARCH_X86, CS_MODE_64, CS_MODE_ARM, Cs, arm64, x86
from z3 import And, BitVec, BitVecVal, Extract, Implies, LShR, Not, Solver, UGE, ULE, ULT, ZeroExt, simplify, unsat

LANES, FRAME = 12, 128 + 4096
WIDE = {f'{p}{r}': (f'r{r}', n) for r in ('ax', 'bx', 'cx', 'dx', 'si', 'di', 'bp', 'sp') for p, n in (('r', 64), ('e', 32))} | {f'r{i}{p}': (f'r{i}', n) for i in range(8, 16) for p, n in (('', 64), ('d', 32))}

def names(x): return {str(x)} if x.num_args() == 0 and not hasattr(x, 'as_long') else set().union(*map(names, x.children()))

class X86:
    jump, stack = 'jne', -16 - FRAME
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

    # What registers and the frame hold in any such state, and what has to be as it was in the end.
    def any_state(self, done, written, moved):
        saved = {a: self.frame[a] for a in (-8, -16)}; self.reg = {r: self.any() for r in self.reg} | {'rsp': self.reg['rsp'], 'rdi': self.out + written}
        self.frame = saved | {8 * k - 16 - FRAME: x for k, x in enumerate([d + x for d, x in zip(self.data, moved)] + [self.n - done, self.lanes])}
    def restored(self): return all(self.reg[r].eq(self.before[r]) for r in ('rbx', 'rbp')) and simplify(self.reg['rsp'] - self.sp).as_long() == 0

    def run(self, code):
        loop = next(i for i in code if i.mnemonic == self.jump); head = next(k for k, i in enumerate(code) if i.address == loop.operands[0].imm); back = code.index(loop); assert sum(i.mnemonic[0] in 'jb' and i.mnemonic != 'bfxil' for i in code) == 1
        for i in code[:head]: self.step(i)
        for claim in self.invariant(BitVecVal(0, 64), 0): self.prove(claim, 'the invariant at first')
        assert simplify(self.reg.get('rsp', self.sp) - self.sp).as_signed_long() == self.stack
        # Any state of which it holds.
        done, written, moved = self.any(), self.any(), [self.any() for _ in range(LANES)]; self.facts += [ULT(done, self.n)] + [ULE(x, 8 * done) for x in moved]
        # Products are slow to reason about: `written` and `room` stand for a group's size times `done` and `n`, of which this is enough.
        fits = lambda written, room: And(ULE(written, room), UGE(room - written, self.group), ULT(room, 1 << 47)); self.prove(fits(self.group * done, self.group * self.n), 'products'); self.facts.append(fits(written, self.room))
        self.any_state(done, written, moved)
        for i in code[head:back]: self.step(i)
        for claim in self.invariant(done + 1, written + self.group): self.prove(Implies(Not(self.zero), claim), 'the invariant after a group')
        self.facts.append(self.zero); self.result = {}
        for i in code[back + 1:]: self.step(i)
        for k in range(LANES): self.prove(ULE(self.result[k] - self.data[k], 8 * self.n), 'where lanes end')
        assert sorted(self.result) == list(range(2 * LANES)) and self.restored()

# Without a stack: everything is in registers.
class Arm(X86):
    jump, stack, at = 'b.ne', 0, [f'x{k}' for k in (*range(10, 18), *range(24, 28))]  # Where the lanes' addresses are.
    def __init__(self, table, group):
        super().__init__(table, group); self.reg = {f'{f}{k}': BitVec(f'{f}{k}_before', 64) for f, n in (('x', 31), ('d', 2)) for k in range(n)}; self.before = dict(self.reg); self.reg |= dict(x8=self.lanes, x9=self.book, x28=self.out, x30=self.n)
    def name(self, i, reg): x = i.reg_name(reg); return 'x30' if x == 'lr' else x
    def get(self, i, k):
        o = i.operands[k]
        if o.type == arm64.ARM64_OP_IMM: return BitVecVal(o.imm, 64)
        name = self.name(i, o.reg); x = self.reg['x' + name[1:]] if name[0] == 'w' else self.reg[name]; x = ZeroExt(32, Extract(31, 0, x)) if name[0] == 'w' else x
        assert o.shift.type in (arm64.ARM64_SFT_INVALID, arm64.ARM64_SFT_LSR); return LShR(x, o.shift.value) if o.shift.type == arm64.ARM64_SFT_LSR else x
    def set(self, i, value): name = self.name(i, i.operands[0].reg); assert name[0] in 'xwd'; self.reg['x' + name[1:] if name[0] == 'w' else name] = simplify(ZeroExt(32, Extract(31, 0, value)) if name[0] == 'w' else value)
    def step(self, i):
        op, v, what = i.mnemonic, lambda k: self.get(i, k), f'{i.mnemonic} {i.op_str}'; assert not i.writeback
        if op in ('ldr', 'str', 'ldrh', 'strh'):
            m = i.operands[1].mem; assert i.operands[1].shift.type == arm64.ARM64_SFT_INVALID and i.operands[1].ext == arm64.ARM64_EXT_INVALID; address = self.reg[self.name(i, m.base)] + (self.reg[self.name(i, m.index)] if m.index else 0) + BitVecVal(m.disp, 64); size = 2 if op[-1] == 'h' else 8; assert size == 2 or self.name(i, i.operands[0].reg)[0] == 'x'
            if op[0] == 's': self.access(address, size, 'w', what, Extract(8 * size - 1, 0, v(0)))
            else: x = self.access(address, size, 'r', what); self.set(i, x if size == 8 else ZeroExt(48, x))
        elif op in ('mov', 'fmov'): self.set(i, v(1))
        elif op in ('add', 'and', 'orr', 'subs'):
            a, b = v(1), v(2); x = {'add': a + b, 'and': a & b, 'orr': a | b, 'subs': a - b}[op]; self.set(i, x)
            if op == 'subs': self.zero = x == 0
        elif op == 'clz': v(1); x = self.any(); self.facts.append(ULE(x, 64)); self.set(i, x)
        elif op == 'lsr': v(1); v(2); self.set(i, self.any())
        elif op == 'ubfiz': low, width = i.operands[2].imm, i.operands[3].imm; self.set(i, (v(1) & ((1 << width) - 1)) << low)
        elif op == 'bfxil': low, width = i.operands[2].imm, i.operands[3].imm; mask = (1 << width) - 1; self.set(i, v(0) & ~BitVecVal(mask, 64) | LShR(v(1), low) & mask)
        elif op == 'nop': pass
        else: raise AssertionError(f'unknown: {what}')
    def invariant(self, done, written): return [ULT(done, self.n), self.reg['x28'] == self.out + written, self.reg['x30'] == self.n - done, self.reg['d0'] == self.lanes, self.reg['d1'] == self.before['x19'], self.reg['x19'] == self.book] + [ULE(self.reg[r] - d, 8 * done) for r, d in zip(self.at, self.data)]
    def any_state(self, done, written, moved): self.reg = {r: self.any() for r in self.reg} | dict(x28=self.out + written, x30=self.n - done, d0=self.lanes, d1=self.before['x19'], x19=self.book) | {r: d + x for r, d, x in zip(self.at, self.data, moved)}
    def restored(self): return self.reg['x19'].eq(self.before['x19'])

def find(text, take, give):
    at = -1
    while (at := text.find(take, at + 1)) >= 0: yield at, text.index(give, at) + len(give)
proven = []
for path in sys.argv[1:]:
    arm = open(path, 'rb').read(20)[18] == 183; md = Cs(CS_ARCH_ARM64, CS_MODE_ARM) if arm else Cs(CS_ARCH_X86, CS_MODE_64); md.detail = True
    for line in subprocess.run(['llvm-objdump', '-h', path], capture_output=True, text=True, check=True).stdout.splitlines():
        part = line.split()
        if len(part) < 5 or not part[1].startswith('.text'): continue
        text = subprocess.run(['llvm-objcopy', f'--dump-section={part[1]}=/dev/stdout', path, '/dev/null'], capture_output=True, check=True).stdout if int(part[2], 16) else b''
        # On x86-64, between the only places where a frame of this size is taken and given back; on ARM, from where x19 is saved to where it is restored.
        take, give, before, behind = (bytes.fromhex('0001679e 6102679e f30309aa'), bytes.fromhex('3300669e'), 0, 0) if arm else (b'\x48\x81\xec' + FRAME.to_bytes(4, 'little'), b'\x48\x81\xc4' + FRAME.to_bytes(4, 'little'), 2, 2)
        for start, end in find(text, take, give):
            start -= before; end += behind; code = list(md.disasm(text[start:end], start)); assert code[-1].address + code[-1].size == end
            if arm: table = 1 << next(i for i in code if i.mnemonic == 'ubfiz').operands[3].imm; group = next(i for i in code if i.mnemonic == 'add' and i.op_str.startswith('x28, x28, #')).operands[2].imm
            else: assert code[0].mnemonic == code[1].mnemonic == 'push' and code[-1].mnemonic == 'pop'; mask = next(i for i in code if i.mnemonic == 'mov' and i.op_str.startswith('r9, 0x')); table = (1 << 64) - (mask.operands[1].imm & (1 << 64) - 1); group = LANES * sum(i.mnemonic == 'add' and i.op_str == 'rdi, 0xc' for i in code)
            assert (table, group) in ((512, 72), (2048, 60)); p = (Arm if arm else X86)(table, group); p.run(code); proven.append(table); print(f'{table} entries: {len(code)} instructions, {p.checks} proofs')
assert sorted(set(proven)) == [512, 2048], 'both loops have to be there'
