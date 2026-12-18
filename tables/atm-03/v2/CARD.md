# ATM-03 v2 — internal table card (private)

Same simulator as v1 (ADR 0163); version 2 carries the calibration curve of a campaign of 10^6 attempts on its own seeds. The rest is v1's card.

| Field | Value |
| --- | --- |
| Name · family | Extreme rainfall · ATM |
| Question | How large can the 24-hour rainfall total at one grid cell become under a given storm climate, and which footprint, duration, position and temperature go with the most extreme totals? |
| Model | A space–time stochastic rain model (Neyman–Scott storms and convective cells whose intensity depends on daily maximum temperature) on a 32 × 32 grid of points 2 km apart, July parameters of the central Basque Country, 240 h of spin-up and 768 observed hours. A statistical rain generator, not convective physics |
| S | Largest 24-hour rain accumulation in mm at any grid point and any hour from 23 to 767 (installed devnet curve from 262,144 attempts; calibration pass of 1,000,000 attempts done on 2026-12-14) |
| Class | cost M (measured, mean 4.4 × 10⁷, p95 6.8 × 10⁷ cycles; catalogue class S, above the class S budget) · safety P · dynamics noise-driven · robustness persistence above the 95 % limit accepted (ADR 0085) |
| Descriptors | 8: intensity, area above 100 mm, duration, location x, location y, timing, peak hourly rain, temperature |
| What an extreme means | A 24-hour total far above the usual maximum of an attempt, of the size that drives flash floods in small catchments |
| Known limits | Cells are statistical objects with no moisture budget, storm motion or orography; exponential cell intensities give lighter tails than observed; one region and one month; the published fit targets gauge moments, not the maximum of 24-hour sums over a grid. Mean point rainfall comes out 4.2 % below the Neyman–Scott value because of edge truncations. The shared robustness band of 50 % to 95 % cannot be reached with this multiplicative noise, so persistence above 95 % was accepted |
| Known-result evidence | Storms per attempt 3.063 and 109.697 against the expected 3.070 and 109.719; mean observed maximum temperature 26.715 °C against 26.719 °C. Real-data comparison is not a like-for-like test (D = 0.50) and the TDD names no published statistic the table must reproduce. Golden vectors 1,000/1,000 bit for bit on the reference simulator (Linux, Windows), the CPU engine (Linux; Windows portable and AVX2 builds) and the CUDA engine (Linux, Windows; one NVIDIA RTX 5070 Ti laptop GPU) |
| Not done | Decision on the catalogue cost class (S) against the measured class (M); like-for-like real-data comparison; safety review by a named reviewer (manifest reviewer fields empty); domain review (hydrometeorology); the founder's own signature (signed under delegation only); conformance on macOS, ARM, AMD and Apple GPUs and on other NVIDIA architectures |
| Activation | devnet and public testnet only; mainnet needs the whole check list and the founder's signature |
| Founder signature | delegated under ADR 0055 (2026-11-25) |
