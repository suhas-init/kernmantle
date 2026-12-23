(() => {
  if (globalThis.kernmantlePage) return;
  globalThis.kernmantlePage = true;
  browser.runtime.onMessage.addListener(({op,arg}) => {
    if (op === "find") return Promise.resolve(window.find(arg,false,false,true,false,false,false));
    if (!["top","bottom","scroll"].includes(op)) return;
    const y = op === "top" ? 0 : op === "bottom" ? document.documentElement.scrollHeight :
      scrollY + Math.sign(arg) * (Math.abs(arg) === 1 ? 240 : (Math.abs(arg)-1)*innerHeight);
    window.scrollTo({top:y,behavior:"instant"});
    return Promise.resolve(Math.abs(scrollY - Math.max(0,Math.min(y,window.scrollMaxY))) < 2);
  });
})();
