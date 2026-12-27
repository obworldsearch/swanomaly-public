# Security policy

Report a vulnerability privately. Do not open a public issue or post it in a chat. The current reporting channel is on https://swanomaly.org/security (if no address is shown there yet, send a private message through https://swanomaly.org/contact without describing the problem in public).

Include what you found and where (component and version), the steps or a proof of concept, and what an attacker could do. Please allow a reasonable time for a fix before talking about it; we credit people who ask.

**In scope:** consensus rules and node (including replay of attempts and shares), miner and packages, reference pool, wallets, public API and explorer, website.
**Especially wanted:** forged or replayed blocks or shares; a replay that differs between machines; steering the table draw; loss or theft of funds; bypass of package verification; a pool template that pays another address.
**Out of scope:** volumetric denial of service, social engineering, physical attacks, third-party services, scanner output without a demonstrated impact.

Test only on your own accounts and a local development network. Releases are checked with `SHA256SUMS` and a `minisign` signature.
