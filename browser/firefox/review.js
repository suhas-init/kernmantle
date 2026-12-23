"use strict";
browser.runtime.getBackgroundPage().then(bg => {
  const pending = bg.review();
  if (!pending) return;
  document.querySelector("#detail").textContent = pending.text;
  document.querySelector("div").hidden = false;
  document.getElementById("deny").focus();
  for (const id of ["deny","allow"]) {
    document.getElementById(id).onclick = () => {
      bg.answer(pending.id,id === "allow");
      window.close();
    };
  }
});
