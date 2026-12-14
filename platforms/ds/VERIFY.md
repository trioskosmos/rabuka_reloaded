# DS in-match verification checklist (user-run)

Everything below is implemented and build/test-verified headless
(DS ROM builds clean, engine suite green), but was never visually
confirmed in gameplay — by design, per instructions not to drive
the emulator here. Run `test_ds_mp.bat` (or any single instance)
and check each box on a live board:

- [ ] Deploy animation: a played member slides hand → stage (not teleport)
- [ ] Corner ticks: actionable/selected cards show 2 gold corner ticks, no filled bars; empty slots are transparent with `-`
- [ ] Live card in hand renders landscape (not portrait-squished)
- [ ] Heart icons in ability/action text render as colored heart glyphs (not `heart01` words); blade/energy/score remain words
- [ ] Tap a hand card: its action row highlights; second tap cycles area/baton rows
- [ ] Two-tap deploy: tap hand card, then tap Left/Center/Right stage area → deploys there
- [ ] Baton sheet: tap a hand card with baton options → sheet opens (art preview top, variant list bottom); tap row or A executes, B cancels
- [ ] Y key on a baton row opens the same sheet; Y elsewhere does nothing
- [ ] Mulligan / live-set: tap hand cards on the board to toggle (ticks = selected), auto-completes at count
- [ ] Non-hand multi-pick (e.g. discard from waitroom): art-grid toggles, dimmed cards shown as text boxes
- [ ] Hand paging: Select (or tap the `HAND n` label) cycles the hand window when hand > 10
- [ ] Waiting side: top screen shows the waiting indicator (not a frozen menu); B aborts the wait
- [ ] Grid cursor-cell tap opens detail instead of confirming; tap other cell picks it
- [ ] Rematch: after first language pick, later matches skip the language screen; mode/deck cursors restore
- [ ] Start menu: Controls + Self-Test entries work; Self-Test refuses during link matches; Perf shows LINK tx/rx in a link match
- [ ] Choice lists (target/position/heart) render on the bottom touch screen as tappable rows
