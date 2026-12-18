# ATM-04 v1 — internal table card (private)

| Field | Value |
| --- | --- |
| Name · family | Cyclone intensity · ATM |
| Question | How high can the peak sustained wind of a cyclone become under a given environmental climate, and which pressure, radius of maximum wind and intensification rate go with the most extreme storms? |
| Model | The fast intensity simulator of Emanuel (2017) in a synthetic environment: a random-phase shear series, and per-attempt potential intensity, mixed-layer depth and translation speed drawn in published ranges; 5,376 leap-frog steps (14.9 days). An empirical construct, not a full hurricane model |
| S | Maximum of the model wind V over the run, in m/s (an attempt whose initial shear exceeds 12 m/s has S = 0) (installed devnet curve from 1,048,576 attempts; calibration pass of 1,000,000 attempts done on 2026-12-14) |
| Class | cost M (measured, mean 2.2 × 10⁷, p95 2.8 × 10⁷ cycles; catalogue class M) · safety P · dynamics noise-driven · robustness 112 of 128 events persist (87 %, inside the 50 % to 95 % band) |
| Descriptors | 8: peak wind, minimum pressure, radius of maximum wind, intensification rate, time to peak, ocean feedback, shear at the peak, ratio to potential intensity |
| What an extreme means | A storm whose peak sustained wind is far above the usual peak of an attempt, with the fastest intensification |
| Known limits | Not an axisymmetric model in the strict sense: radius and pressure are diagnosed from empirical relations, and the pressure is the eyewall pressure; the environment is synthetic, with no land or track; no eyewall replacement; the model wind has no averaging period. Several open rows were adopted as proposals (no relative-humidity draw, no potential-intensity fluctuation, no translation in S, latitude fixed at 20° as a stopgap), and the pressure descriptor is a monotone function of S. Against real data the model is close but not the same (D = 0.20; model maximum 88.5 m/s against 95.2) |
| Known-result evidence | The shear fit reproduces the published quartiles of 4.5 and 11.0 m/s (a fit, not a validation of intensity); mean S over potential intensity 0.642, lower under strong shear (0.472 above 9 m/s) than under weak shear (0.717 below 5 m/s), as the model intends. Golden vectors 1,000/1,000 bit for bit on the reference simulator (Linux, Windows), the CPU engine (Linux; Windows portable and AVX2 builds) and the CUDA engine (Linux, Windows; one NVIDIA RTX 5070 Ti laptop GPU) |
| Not done | Safety review by a named reviewer (manifest reviewer fields empty); domain review (tropical meteorology); the founder's own signature (signed under delegation only); decision on the open latitude value and the other proposals (FQ-258); conformance on macOS, ARM, AMD and Apple GPUs and on other NVIDIA architectures |
| Activation | devnet and public testnet only; mainnet needs the whole check list and the founder's signature |
| Founder signature | delegated under ADR 0055 (2026-11-25) |
