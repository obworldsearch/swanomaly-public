# The AI models

The genesis wrote eight models: seven that learn with a mined table, and a training-only one (SPA-10). The model of ATM-03 has been paused since that table left the draw at block 302, so seven learn today.

## How they are trained

- Every full node computes the steps while it checks each block; the mining work computes none of them, and more miners do not train a model faster.
- A block of a mined table advances that table's model by one step. A training-only model takes one step with every block.
- A step is a small integer computation: 32 records drawn from the training file by a seed taken from the parent block.
- Each model is a logistic regression or a network with one hidden layer, at most about a hundred parameters.
- The data file is fixed at genesis and its hash is in the chain state. A node without the right file stops.
- Every block also scores the model on a few held-out records. Scores are summed over windows of 720 blocks and compared with the constant answer "the average rate of the training data". The first window closes at block 1,439; from then on the explorer shows every closed one.

## The models

| Table | Question | Data | Training / held-out records | Inputs | Parameters |
| --- | --- | --- | --- | --- | --- |
| ATM-03 (paused) | 25.4 mm of rain or more the next day at a station? | NOAA GHCN-Daily (US) | 60,970 / 15,349 | 7 | 73 |
| ATM-04 | A cyclone gains 30 kt or more in 24 h? | NOAA HURDAT2 | 15,269 / 9,861 | 5 | 57 |
| SWX-01 | Kp reaches 5 within 24 h? | NASA OMNI2; GFZ Kp (CC BY 4.0) | 76,245 / 28,915 | 5 | 6 |
| SWX-04 | Was a Kepler candidate confirmed or rejected? | Lissauer et al. 2024 (CC BY 4.0) | 5,504 / 1,297 | 10 | 97 |
| SPA-06 | Was a TESS candidate confirmed or rejected? | Guerrero et al. 2021 (CC BY 4.0); MAST light curves | 403 / 135 | 10 | 11 |
| FIN-01 | A euro reference rate moves 1 % or more the next day? | European Central Bank rates, modified | 14,388 / 11,794 | 6 | 33 |
| PHY-12 | Is a muon pair in the 3.0 to 3.2 GeV mass window? | CMS open data 2012 (CC0) | 200,000 / 100,000 | 8 | 81 |
| SPA-10 | Was a signal in a TESS light curve labelled planet or false positive? | MAST light curves; labels of Guerrero et al. 2021 (CC BY 4.0) | 361 / 217 | 64 | 65 |

## Limits

- Small models on small or simple inputs; they stop improving after some days of blocks. Better results would need richer inputs or new data, which means a protocol upgrade.
- The vetting models (SWX-04, SPA-06, SPA-10) imitate the decisions recorded in a catalogue on resolved candidates, partly made from the same properties; they find no planet and claim none. None of them is the physics of its table.
- PHY-12 learns a correlation physicists expect; it is not a physics result. CERN and the CMS experiment do not endorse it.
- The SWX-01 model barely improves on looking at the past Kp alone, and its data arrive with a delay.
- FIN-01 is no tool for trading.

## Reading a model

Node RPC `get_model`, API `/v1/ai`, `/v1/ai/history`, `/v1/ai/{table_id}/weights`, and the AI pages of the explorer.

SWX-04: Catalogue of Kepler candidates of Lissauer et al. 2024 (Planetary Science Journal 5, 152, arXiv 2311.00238), CC BY 4.0, modified: ten columns selected and transformed. SPA-06: TESS Objects of Interest catalogue of Guerrero et al. 2021 (arXiv 2103.12538), CC BY 4.0, and our measurements on TESS light curves from the Mikulski Archive for Space Telescopes (MAST), modified. SPA-10: TESS light curves from the Mikulski Archive for Space Telescopes (MAST) and labels of the TESS Objects of Interest catalogue of Guerrero et al. 2021 (arXiv 2103.12538), CC BY 4.0, modified. No data provider endorses Swanomaly. No legal certification of these rights has been obtained. That the CC BY 4.0 licence of an arXiv article also covers its data table or ancillary file is our reading, not a statement of its authors.
