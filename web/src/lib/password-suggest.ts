export function suggestPassword(): string {
  const chars = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789"
  let out = ""
  const buf = new Uint8Array(14)
  // Solo CSPRNG: sin alternativa con Math.random.
  crypto.getRandomValues(buf)
  for (const b of buf) out += chars[b % chars.length]
  return out
}
