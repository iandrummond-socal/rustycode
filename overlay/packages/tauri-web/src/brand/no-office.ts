// RustyCode ships without the built-in Word/Excel/PowerPoint viewers (about 35 MB of engines). This stands in for
// upstream's `gui-plugins/src/microsoft-office/renderer.tsx` (see vite.config.ts): the plugin still exists, but
// registers no viewers, so none of the engines are bundled.
const setup = () => {}

export default setup
