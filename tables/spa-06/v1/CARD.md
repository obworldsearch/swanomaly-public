# SPA-06 v1 — internal table card (private)

| Field | Value |
| --- | --- |
| Name · family | Superflare · SPA |
| Question | In 1,000 years, how large can the largest flare of a Sun-like energy store be? |
| Model | Free energy that grows steadily and drops by random flares (Wheatland 2008, 2009; δ = 0), calibrated to a published superflare index and rate. A statistical energy budget, not stellar physics |
| S | log₁₀ of the largest flare energy in erg (mean 34.26, s.d. 0.41, largest of 2²⁰ attempts 35.196) |
| Class | cost S (measured) · safety P · dynamics noise-driven |
| Descriptors | energy, waiting time before it, share of the store released, duration proxy (a function of energy), timing, gap to the second largest |
| What an extreme means | A flare that empties most of a store that had filled to its roll-over |
| Known limits | Non-dimensional model with three calibrations; above about 19 bits the devnet curve asks for flares beyond the end point of the accepted tail fit; splitting dies out |
| Known-result evidence | Two analytic cases of Wheatland (2008); the published γ = 1.5 case (index 1.501, exponential waits; mean energy 762 against the approximate formula's 625); calibrated index 1.801 and 0.980 superflares per 800 years; measured solar flares are common values of the 1,000-year maximum |
| Not done | GPU kernels, engine library, cross-platform conformance, certification timing, planted-event set, 10⁸ testnet pass, domain and safety reviews, reading of row 27 |
| Activation | devnet only |
| Founder signature | empty |
