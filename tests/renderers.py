"""Smoke-test the built site with Playwright and a WebGPU-capable Chromium."""

import os
import sys
from urllib.parse import urlsplit

from playwright.sync_api import sync_playwright


URL = sys.argv[1] if len(sys.argv) > 1 else "http://localhost:8080/"
GPU = "pkg/cascade_ca_bg.wasm"
GL = "pkg/webgl2/cascade_ca_bg.wasm"
NO_GPU = "Object.defineProperty(navigator, 'gpu', {value: undefined});"


def check(browser, name, expected, script="", query=""):
    page = browser.new_page(viewport={"width": 961, "height": 640})
    page.set_default_timeout(10000)
    errors, modules = [], []
    page.on("pageerror", lambda error: errors.append(str(error)))

    def record(request):
        path = urlsplit(request.url).path
        if path.endswith(".wasm"):
            modules.append(path[path.rindex("pkg/"):])

    page.on("request", record)
    if script:
        page.add_init_script(script)
    page.goto(URL + query, wait_until="domcontentloaded")
    page.wait_for_selector("#warn-proceed:visible, canvas[data-renderer], #error:visible")
    if page.is_visible("#warn-proceed"):
        page.click("#warn-proceed")

    if expected:
        renderer = "webgl2" if expected[-1] == GL else "webgpu"
        page.wait_for_selector(f'canvas[data-renderer="{renderer}"]')
        page.wait_for_selector("#handle1[aria-valuenow]")
        page.click("#btn-fwd")
        page.click("#btn-back")
        page.click("#cam-head")
        page.select_option("#preset", "1")
        page.click("#cam-head")
        page.set_viewport_size({"width": 393, "height": 853})
        page.wait_for_function("document.querySelector('canvas').width === 393")
        if renderer == "webgl2":
            assert page.evaluate("document.querySelector('canvas').getContext('webgl2').getError()") == 0
            if query:
                page.evaluate("""document.querySelector('canvas').getContext('webgl2')
                    .getExtension('WEBGL_lose_context').loseContext()""")
                page.wait_for_selector("#error:visible")
                assert "lost" in page.inner_text("#error-detail")
    else:
        page.wait_for_selector("#error:visible")
        assert "WebGL 2" in page.inner_text("#error-detail")

    assert modules == expected, (name, modules)
    assert not errors, (name, errors)
    page.close()
    print(f"Passed {name}")


with sync_playwright() as playwright:
    browser = playwright.chromium.launch(
        executable_path=os.environ.get("CHROMIUM_PATH"),
        args=["--enable-unsafe-webgpu", "--enable-unsafe-swiftshader"],
    )
    check(browser, "WebGPU", [GPU])
    check(browser, "forced WebGL 2", [GL], query="?renderer=webgl2")
    check(browser, "no WebGPU", [GL], NO_GPU)
    check(browser, "no adapter", [GL], "navigator.gpu.requestAdapter = async () => null")
    check(browser, "adapter rejection", [GL], "navigator.gpu.requestAdapter = async () => { throw new Error() }")
    check(browser, "device failure", [GPU, GL],
          "GPUAdapter.prototype.requestDevice = async () => { throw new Error('test') }")
    check(browser, "neither API", [], NO_GPU + "HTMLCanvasElement.prototype.getContext = () => null")
    browser.close()
