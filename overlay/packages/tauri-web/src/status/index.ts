// A status dot at the top right of each sidebar session card (a RustyCode addition). It is plain CSS keyed on the
// `data-status` attribute OpenCode already puts on every card, so nothing in the card's code is touched:
//   working            a blinking blue dot (the sub-agent rows use the same blue)
//   approval / input   an orange-red dot with a ring that keeps pulsing outward, plus a faint orange-red tint on the
//                      row: the session is blocked on you
//   done               a solid green dot: finished and not yet opened
//   failed             a solid crimson dot
// With macOS Reduce Motion on, the dots still blink (opacity only, which is not the kind of motion that setting is for);
// only the outward-spreading ring is swapped for the same slow blink.
const css = `
[data-slot="sidebar-inbox-item"]{position:relative}
[data-slot="sidebar-inbox-item"][data-status="working"]::after,
[data-slot="sidebar-inbox-item"][data-status="approval"]::after,
[data-slot="sidebar-inbox-item"][data-status="input"]::after,
[data-slot="sidebar-inbox-item"][data-status="failed"]::after,
[data-slot="sidebar-inbox-item"][data-status="done"]::after{content:"";position:absolute;top:12px;right:10px;width:8px;height:8px;border-radius:50%;pointer-events:none}
[data-slot="sidebar-inbox-item"][data-status="working"]::after{background:#3b82f6;animation:rc-dot-blink 1.1s ease-in-out infinite}
[data-slot="sidebar-inbox-item"][data-status="approval"]::after,
[data-slot="sidebar-inbox-item"][data-status="input"]::after{background:#ff5a1f;animation:rc-dot-ping 1.6s ease-out infinite}
[data-slot="sidebar-inbox-item"][data-status="failed"]::after{background:#c81e3a}
[data-slot="sidebar-inbox-item"][data-status="done"]::after{background:#2ecc71}
[data-slot="sidebar-inbox-item"][data-status="approval"],
[data-slot="sidebar-inbox-item"][data-status="input"]{background:rgba(255,90,31,.10)}
[data-slot="sidebar-inbox-item"]:is([data-status="working"],[data-status="approval"],[data-status="input"],[data-status="failed"],[data-status="done"]) > span:first-child{padding-right:16px}
@keyframes rc-dot-blink{0%,100%{opacity:1}50%{opacity:.15}}
@keyframes rc-dot-ping{0%{box-shadow:0 0 0 0 rgba(255,90,31,.75)}100%{box-shadow:0 0 0 8px rgba(255,90,31,0)}}
@media (prefers-reduced-motion:reduce){[data-slot="sidebar-inbox-item"]:is([data-status="approval"],[data-status="input"])::after{animation:rc-dot-blink 1.6s ease-in-out infinite}}
`

const style = document.createElement("style")
style.setAttribute("data-rustycode-status", "")
style.textContent = css
document.head.append(style)

export {}
