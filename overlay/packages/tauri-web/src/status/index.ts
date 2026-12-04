// A status dot at the top right of each sidebar session card (a RustyCode addition). It is plain CSS keyed on the
// `data-status` attribute OpenCode already puts on every card, so nothing in the card's code is touched:
//   working            a blinking orange dot (the same dot the sub-agent rows use)
//   approval / input   a solid yellow dot with a ring that keeps pulsing outward, plus a faint yellow tint on the row:
//                      the session is blocked on you
//   failed             a solid red dot
// Reduced-motion users get the same dots without the animation.
const css = `
[data-slot="sidebar-inbox-item"]{position:relative}
[data-slot="sidebar-inbox-item"][data-status="working"]::after,
[data-slot="sidebar-inbox-item"][data-status="approval"]::after,
[data-slot="sidebar-inbox-item"][data-status="input"]::after,
[data-slot="sidebar-inbox-item"][data-status="failed"]::after{content:"";position:absolute;top:12px;right:10px;width:8px;height:8px;border-radius:50%;pointer-events:none}
[data-slot="sidebar-inbox-item"][data-status="working"]::after{background:#d9561f;animation:rc-dot-blink 1.1s ease-in-out infinite}
[data-slot="sidebar-inbox-item"][data-status="approval"]::after,
[data-slot="sidebar-inbox-item"][data-status="input"]::after{background:#ffd60a;animation:rc-dot-ping 1.6s ease-out infinite}
[data-slot="sidebar-inbox-item"][data-status="failed"]::after{background:#e5484d}
[data-slot="sidebar-inbox-item"][data-status="approval"],
[data-slot="sidebar-inbox-item"][data-status="input"]{background:rgba(255,214,10,.10)}
[data-slot="sidebar-inbox-item"]:is([data-status="working"],[data-status="approval"],[data-status="input"],[data-status="failed"]) > span:first-child{padding-right:16px}
@keyframes rc-dot-blink{0%,100%{opacity:1}50%{opacity:.15}}
@keyframes rc-dot-ping{0%{box-shadow:0 0 0 0 rgba(255,214,10,.75)}100%{box-shadow:0 0 0 8px rgba(255,214,10,0)}}
@media (prefers-reduced-motion:reduce){[data-slot="sidebar-inbox-item"]::after{animation:none !important}}
`

const style = document.createElement("style")
style.setAttribute("data-rustycode-status", "")
style.textContent = css
document.head.append(style)

export {}
