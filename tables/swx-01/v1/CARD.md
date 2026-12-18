# SWX-01 v1 — internal table card (private)

| Field | Value |
| --- | --- |
| Name · family | Geomagnetic superstorm · SWX |
| Question | How deep can a geomagnetic storm become in one year of solar maximum, how long do its main phase and recovery last, and does it come from one coronal mass ejection or from successive ones? |
| Model | The hourly Burton ring-current equation for the Dst index, driven over 8,192 hours of solar maximum by interplanetary coronal mass ejections that arrive as a Poisson process, with lognormal marks and a Lundquist-shaped southward field. An assembled driver on the Burton core only, not a published joint model |
| S | Minus the minimum Dst over the window, in nT (installed devnet curve from 1,048,576 attempts; calibration pass of 1,000,000 attempts done on 2026-12-14) |
| Class | cost S (measured, mean 1.0 × 10⁶, p95 1.4 × 10⁶ cycles; catalogue class S) · safety P · dynamics noise-driven · robustness 99 of 128 events persist (77 %, inside the 50 % to 95 % band) |
| Descriptors | 6: Dst minimum, main-phase duration, recovery, onset, successive ejections, storm count |
| What an extreme means | A storm with a very deep Dst minimum, typically from fast ejections with strong, long southward fields or from successive ejections |
| Known limits | Against real data the tail is deeper than the record (model 99th percentile 1,093 nT against a real maximum of 589 nT in 22 blocks); the table must not be described as calibrated in its tail, it is a stress range for rare scenarios (founder decision of 2026-12-05, ADR 0126). The speed spread alone could not bring the share of severe storms to the published target (FQ-257), so its value is a free choice. The Burton core errs for great storms and extrapolates beyond about −1,000 nT; the model's recovery is much shorter than published recoveries; no sheath field or pressure pulses; solar maximum only |
| Known-result evidence | The single-ejection steady state matches the equation (unit test passes, exact discrete value to 0.01 nT); 15.37 ejections per window against the TDD's 15.33. Real-data comparison shows the heavy tail described above. Golden vectors 1,000/1,000 bit for bit on the reference simulator (Linux, Windows), the CPU engine (Linux; Windows portable and AVX2 builds) and the CUDA engine (Linux, Windows; one NVIDIA RTX 5070 Ti laptop GPU) |
| Not done | Calibration of the storm-class ratio and of the recovery time; a second ring-current core (the alternative core was not adopted); safety review by a named reviewer (manifest reviewer fields empty); domain review (space weather); the founder's own signature (signed under delegation only); conformance on macOS, ARM, AMD and Apple GPUs and on other NVIDIA architectures |
| Activation | devnet and public testnet only; mainnet needs the whole check list and the founder's signature |
| Founder signature | delegated under ADR 0055 (2026-11-25) |
