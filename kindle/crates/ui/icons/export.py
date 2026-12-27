#!/usr/bin/env python3
"""Writes this folder's SVG files from the design page (a development tool).

usage: export.py path/to/design/index.html

The page's own script builds the icons, so headless Chrome runs it. Set CHROME
if Chrome is elsewhere. The build step reads only the SVG files.
"""
import json, os, pathlib, re, subprocess, sys, tempfile, urllib.parse

CHROME = os.environ.get("CHROME", "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome")
HOOK = """<script>
(function(){
  var out={};
  I.forEach(function(x){ out[x.id]={box:256,body:x.svg}; });
  function t(b){ return {box:24,body:'<g fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">'+b+'</g>'}; }
  out['tiny-clock']=t(T_CLOCK); out['tiny-page']=t(T_PAGE); out['tiny-book']=t(T_BOOK);
  for(var p=10;p<=100;p+=10){ var d=document.createElement('div'); d.innerHTML=tinyBatt(p); out['tiny-batt'+p]=t(d.firstChild.innerHTML); }
  document.body.innerHTML='<pre>ICONS'+encodeURIComponent(JSON.stringify(out))+'END</pre>';
})();
</script></body>"""

def main():
    page = pathlib.Path(sys.argv[1]).read_text()
    with tempfile.TemporaryDirectory() as tmp:
        copy = pathlib.Path(tmp, "page.html")
        copy.write_text(page.replace("</body>", HOOK))
        dom = subprocess.run([CHROME, "--headless=new", "--disable-gpu", "--dump-dom", copy.as_uri()],
                             capture_output=True, text=True, check=True).stdout
    icons = json.loads(urllib.parse.unquote(re.search(r"ICONS(.*?)END</pre>", dom, re.S)[1]))
    here = pathlib.Path(__file__).resolve().parent
    # Drawn for this crate: the design has no keyboard signs.
    own = {"warmth0", "warmth1", "warmth2", "shift", "shift-locked", "backspace", "globe", "folder", "up", "star", "star-full", "star-half"}
    for old in here.glob("*.svg"):
        if old.stem not in own:
            old.unlink()
    for name, icon in icons.items():
        (here / f"{name}.svg").write_text(
            f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {icon["box"]} {icon["box"]}" fill="currentColor">{icon["body"]}</svg>\n')
    print(len(icons), "icons")

main()
