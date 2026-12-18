# ATM-11 v1 — internal table card (private)

| Field | Value |
| --- | --- |
| Name · family | Lorenz-96 extremes · ATM |
| Question | How often do the most extreme local energy bursts occur in a noise-forced Lorenz-96 ring, and which site, duration, extent, drift and precursor energy go with them? |
| Model | A ring of 40 dimensionless sites (forcing F = 8) with independent additive white noise (σ = 0.30), stepped with Runge–Kutta 4 plus Euler–Maruyama at dt = 0.05 for 2,048 steps, the first 256 being spin-up. A toy chaotic system, not an atmosphere |
| S | Largest local energy (½X² per site) averaged over a 16-step window, over all 40 sites and steps 271 to 2,047, in model energy units (installed devnet curve from 262,144 attempts; calibration pass of 1,000,000 attempts done on 2026-12-14) |
| Class | cost M (measured, mean 3.9 × 10⁷, p95 4.6 × 10⁷ cycles; catalogue class S, above the class S budget) · safety P · dynamics chaotic (checkpoint test, ADR 0048, lead 158 steps) |
| Descriptors | 10: intensity, site (sine and cosine), timing, persistence, extent, drift of the peak site, precursor energy, sharpness, recovery |
| What an extreme means | A short burst of energy concentrated at one site, far above the usual maximum of an attempt: the model's analogue of an extreme local weather event |
| Known limits | Forty dimensionless variables with no geography, vertical structure or moisture, and "days" come from an assumed 5-day time unit; the per-site noise and the 16-step window have no published counterpart; S is defined on the discrete step at dt = 0.05, not on the continuous equation. There is no real-data observable to compare with |
| Known-result evidence | Configuration K = 40, F = 8 of the published Lorenz-96 setup; step-size test over 40,000 attempts per step: mean S 73.845, 73.927 and 73.864 at dt = 0.05, 0.025 and 0.0125, not distinguishable up to about 10 bits of rarity (deeper tails cannot be tested by direct sampling). Golden vectors 1,000/1,000 bit for bit on the reference simulator (Linux, Windows) and the CPU engine (Linux; Windows portable and AVX2 builds) |
| Not done | CUDA engine (none exists); safety review by a named reviewer (manifest reviewer fields empty); domain review (the README's reference conventions await it); conformance on macOS, ARM, AMD and Apple GPUs; comparison with real data |
| Activation | devnet and public testnet only; mainnet needs the whole check list and the founder's signature |
| Founder signature | signed by the founder |
