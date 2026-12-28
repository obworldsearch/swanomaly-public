# The simulations and their domains

The mainnet draws one of six tables for each block, at equal weight. The genesis had a seventh, ATM-03 (extreme rainfall), which the Table Council withdrew at block 302. Each table has a simulator (the mining work) and a model (trained by the nodes on real data). The two are related by subject, not by data: the model never learns from the simulator's runs.

| Table | Domain | What the miners simulate | What the model learns |
| --- | --- | --- | --- |
| ATM-03 (withdrawn) | Extreme rainfall | A space and time model of rainstorms and the heaviest 24-hour downpour | Heavy rain the next day at US stations |
| ATM-04 | Tropical cyclones | A reduced model of cyclone intensity in a random environment | Rapid intensification of real storms |
| SWX-01 | Geomagnetic storms | The solar wind pushing on the Earth's magnetic field, with random coronal mass ejections | Kp of 5 or more within 24 hours |
| SWX-04 | Radio blackouts | Solar flares that black out high-frequency radio, over about one solar rotation | Vetting of Kepler planet candidates (not ionosphere physics) |
| SPA-06 | Stellar superflares | A random build-up and release of energy in a star | Vetting of TESS planet candidates (not flare physics) |
| FIN-01 | Market crashes | A synthetic market whose daily moves sometimes jump | Large next-day moves of euro reference rates |
| PHY-12 | Particle physics | Simulated counts of muon pairs, scanned for an excess | Which real CMS muon pairs fall in one mass window |

The table definitions are in `tables/<code>/`. A table that a later upgrade adds or changes is announced first ([upgrades](upgrades.md)).
