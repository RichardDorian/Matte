# Website Automation

## Goal

Create modern, understated, distinctive, accessible, and fast websites. Adapt the style to the project and avoid generic templates.

## Skill priorities

- `high-end-visual-design` and `minimalist-ui`: visual direction.
- `frontend-design-review`: check consistency and responsiveness.
- `gsap-core`, `gsap-react`, `gsap-scrolltrigger`, `gsap-performance`: measured and performant animations.
- `web-perf`: loading and performance.
- `blender-web-pipeline`, `threejs-asset-pipeline`, `threejs-fundamentals`, `threejs-webgl`: Blender models and web 3D only when the project needs them.

Only use skills installed on the machine. Respect `prefers-reduced-motion`, mobile devices, and accessibility.

## Preferred MCPs

- **Cloudflare**: Cloudflare documentation and operations when hosting uses Cloudflare.

Check that an MCP is connected before using it. Do not publish, deploy, or spend paid credits without an explicit request.

## Implementation rules

- Inspect the repository, its instructions, and its stack before making changes.
- Reuse the existing stack and conventions; install only necessary dependencies.
- Prefer CSS, SVG, and lightweight animations. Reserve WebGL/Three.js for justified visual needs.
- When 3D models are needed, prefer a locally installed Blender. Check the `PATH` or a user-provided location; do not assume a machine-specific path or install it automatically. If unavailable, use existing assets or ask the user.
- For Blender assets intended for the web: optimize geometry and textures, export as `.glb`, then test in the target browser.
- Keep animations short, useful, and smooth; avoid effects that block interaction.
- Check responsive rendering and performance using the tools already available.
- Write documentation and code in English. Translations displayed to users can use their respective languages.
- Respect the application's architecture and keep the website independent from the OS.
- Keep code readable and maintainable. Use clear names, small focused components, and existing patterns.
- Avoid unnecessary abstractions, wrappers, and defensive checks. Validate data at boundaries where it is needed.
- Keep changes focused and avoid unrelated refactors. Add comments only when they explain something the code cannot make clear.
- Use `humanizer:humanizer` for prose. Keep text concise and natural.
- English is the primary language and French is secondary. Other languages, such as Spanish and German, are supplementary.
- For each feature or code modification review SEO and increase that
