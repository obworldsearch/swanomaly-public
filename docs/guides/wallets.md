# Wallets

The wallets are non-custodial: the keys are made on your device and never sent to the project. Web wallet and desktop application. An Android application is not available yet.

## Make one

1. Open the web wallet or the application and choose a password.
2. Write the 24 words on paper, in two places. Do not photograph them or store them in a cloud note.
3. Copy your address. It is safe to share.

## Addresses

A new wallet's mainnet address starts with `swnm1` and is hybrid: spending needs both an Ed25519 and an ML-DSA-65 signature. The same words give the same addresses in every Swanomaly wallet (coin type 1,000,000). The post-quantum library is young.

## Amounts and fees

1 SWNM = 100,000,000 cygnets. The fee floor is 10 cygnets per byte: about 0.00054 SWNM for a hybrid transfer.

## Care

- Restore the words once on another device and check the same address appears before you trust the wallet with more than a test amount.
- Wait for several blocks before relying on a payment (exchanges are advised to wait 30, about one hour). Mined coins can be spent after 720 blocks.
- Nobody can reset a password, recover lost words or reverse a transaction. Nobody from the project will ever ask for your words.
