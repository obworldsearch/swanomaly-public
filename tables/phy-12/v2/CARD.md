# PHY-12 v2 — internal table card (private)

| Field | Value |
| --- | --- |
| Name · family | Dimuon bump search · PHY |
| Question | In a toy binned dimuon mass spectrum, how large can the largest local excess over the expected counts get when every window position and width is scanned? |
| Model | 300 independent Poisson bins of 10 MeV from 2.0 to 5.0 GeV, whose means are an exponential background plus two narrow peaks, fitted once to the 14,846 events of public open data record 5201 (licence CC0-1.0) that fall in that range. A toy Poisson spectrum: not a particle search, not a physics result, not a discovery, and neither CERN nor the experiments endorse it |
| S | Largest local significance, in sigma, of an excess over the expected counts, scanned over all 5,000 windows of 3 to 20 bins (installed devnet curve from 1,048,576 attempts; calibration pass of 1,000,000 attempts done on 2026-12-14) |
| Class | cost S (measured, mean 1.4 × 10⁶, p95 1.8 × 10⁶ cycles; catalogue class S) · safety P · dynamics noise-driven · robustness 70 of 128 events persist (55 %, inside the 50 % to 95 % band) |
| Descriptors | 6: significance, mass of the maximal window, width, number of windows above 3 sigma (capped at 250), excess counts, distance to the nearest of the two peaks |
| What an extreme means | A chance upward fluctuation of the toy counts with a large local significance; it is a random fluctuation of the toy, not a feature of the real spectrum |
| Known limits | Independent bins, a smooth exponential and two Gaussian peaks, with none of the experiment's selection, acceptance, efficiency or systematic effects; the data are an educational selection. The fit is better than v1 but not perfect (deviance 611.99 for 295 degrees of freedom), and a cubic background term, which the written degree rule does not select, would improve the fit. No claim about real data |
| Known-result evidence | The v2 form fits the same data better than the v1 form (deviance per degree of freedom 2.07 against 6.13); the Poisson sampler is exact at means from 7.7 to 852. The scan statistic on 488 real chunks gives D = 0.056, which is self-consistency only. Golden vectors 1,000/1,000 bit for bit on the reference simulator (Linux, Windows), the CPU engine (Linux; Windows portable and AVX2 builds) and the CUDA engine (Linux, Windows; one NVIDIA RTX 5070 Ti laptop GPU) |
| Not done | Registration with table version 2 by the genesis tooling (TDD registry note, open); re-check of the resonance masses on their source page before launch; safety review by a named reviewer (manifest reviewer fields empty); domain review (particle physics); founder signature of v2; conformance on macOS, ARM, AMD and Apple GPUs and on other NVIDIA architectures |
| Activation | devnet and public testnet only; mainnet needs the whole check list and the founder's signature |
| Founder signature | v1 signed by the founder on 2026-12-02; **v2 signed by the founder on 2026-12-15** (see `docs/tdd/PHY-12-v2.md`) |
