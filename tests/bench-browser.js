// Run in the browser console on the running app. Resets the simulation,
// advances the Builder preset to tick 800, then times 72 frames at 3 ticks
// per frame. Keep the tab visible and use the same viewport on both builds.
(async () => {
  const webgl = document.getElementById("ca-canvas").dataset.renderer === "webgl2";
  const pkg = webgl ? "pkg/webgl2/" : "pkg/";
  const ca = await import(new URL(pkg + "cascade_ca.js", document.baseURI));
  const preset = document.getElementById("preset");
  preset.value = "0";
  preset.dispatchEvent(new Event("change"));
  ca.reset();
  if (!ca.is_paused()) document.getElementById("btn-play").click();
  const start = performance.now();
  for (let i = 0; i < 800; i++) ca.step_forward();
  console.log("800 ticks (ms)", performance.now() - start);
  const samples = [];
  let frame = 0, cpu = 0, since = 0;
  function measure() {
    if (frame % 24 === 0) {
      const now = performance.now();
      if (frame) samples.push({ fps: 24000 / (now - since), msPerTick: cpu / 72 });
      if (frame === 72) {
        console.table(samples);
        return;
      }
      since = now;
      cpu = 0;
    }
    const t = performance.now();
    for (let k = 0; k < 3; k++) ca.step_forward();
    cpu += performance.now() - t;
    frame++;
    requestAnimationFrame(measure);
  }
  requestAnimationFrame(measure);
})();
