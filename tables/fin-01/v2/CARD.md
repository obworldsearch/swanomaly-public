# FIN-01 v1 — internal table card (private)

| Field | Value |
| --- | --- |
| Name · family | Market crash · FIN |
| Question | How deep can a one-day fall of a synthetic index become in a market whose daily dynamics reproduce the stylised facts of a major index, and how do crash depth, trading activity and recovery go together? |
| Model | The DCA-HPM structural stochastic volatility model of Franke & Westerhoff (2012) with working-paper Table 1 values: two aggregate trader groups (fundamentalists and chartists) with switching, a 512-day spin-up and a 256-day window. A stylised synthetic index: no real market, instrument or institution, and no strategy optimised |
| S | Largest one-day fall of the log price in the window, in percent (installed devnet curve from 1,048,576 attempts; calibration pass of 1,000,000 attempts done on 2026-12-14) |
| Class | cost S (measured, mean 1.1 × 10⁶, p95 1.4 × 10⁶ cycles; catalogue class S) · safety P · dynamics noise-driven · robustness 81 of 128 events persist (63 %, inside the 50 % to 95 % band) |
| Descriptors | 7: drawdown, volume, recovery, chartist share, peak-to-trough fall, misalignment, timing |
| What an extreme means | A one-day fall far deeper than the usual worst day of an attempt, which needs a chartist regime on top of the noise |
| Known limits | The tail is far too thin against real returns: the model maximum is a 7.0 % one-day fall, against 17.4 to 20.5 % in the real records, so the table must not be described as having a realistic tail (founder decision of 2026-12-05, ADR 0125; a heavier tail was tested and not adopted). No order book, symmetric returns, constant fundamental, daily resolution, Gaussian group noises; the logistic argument is clamped at ±20 where the TDD says ±40 |
| Known-result evidence | A first look at the stylised facts gives a mean absolute daily return close to the published index value; the other published moments are not compared. Real-data comparison shows the thin tail described above. Golden vectors 1,000/1,000 bit for bit on the reference simulator (Linux, Windows), the CPU engine (Linux; Windows portable and AVX2 builds) and the CUDA engine (Linux, Windows; one NVIDIA RTX 5070 Ti laptop GPU) |
| Not done | Comparison of the other stylised-fact moments; a realistic tail; safety review by a named reviewer (manifest reviewer fields empty); domain review (finance); the founder's own signature (signed under delegation only); conformance on macOS, ARM, AMD and Apple GPUs and on other NVIDIA architectures |
| Activation | devnet and public testnet only; mainnet needs the whole check list and the founder's signature |
| Founder signature | delegated under ADR 0055 (2026-11-25) |
