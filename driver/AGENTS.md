# AGENTS.md

How code is written in this driver lives in the wuma-base workspace, not here:
`.agents/steering/wuma-tracker-driver.md`
(when this repo sits at `repos/wuma-tracker` in wuma-base:
`../../../.agents/steering/wuma-tracker-driver.md`).

Read it before changing anything under `driver/`. In short: the driver reads
only the local player's position and world name, from a hardcoded process,
along hardcoded pointer chains; never add a caller-supplied address, PID,
chain, pattern or write path. A change here needs a new attestation-signed
build (wuma-base `guides/0001-ship-a-driver-change.md`).
