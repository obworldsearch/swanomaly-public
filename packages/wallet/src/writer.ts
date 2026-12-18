// Borsh writer shared by the transaction encoders.
export class Writer {
  private parts: number[] = [];
  u8(v: number) {
    this.parts.push(v & 0xff);
  }
  u32(v: number) {
    for (let i = 0; i < 4; i++) this.parts.push((v >>> (8 * i)) & 0xff);
  }
  u64(v: bigint) {
    if (v < 0n || v > 0xffff_ffff_ffff_ffffn) throw new Error("u64 out of range");
    for (let i = 0n; i < 8n; i++) this.parts.push(Number((v >> (8n * i)) & 0xffn));
  }
  fixed(b: Uint8Array) {
    for (const x of b) this.parts.push(x);
  }
  vec(b: Uint8Array) {
    this.u32(b.length);
    this.fixed(b);
  }
  bytes(): Uint8Array {
    return Uint8Array.from(this.parts);
  }
}
