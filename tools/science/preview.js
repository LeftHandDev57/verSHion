"use strict";
const output = document.querySelector("#drawing");
const message = document.querySelector("#status");
function drawStructure() {
  output.replaceChildren();
  if (!window.SmilesDrawer) return;
  const failed = () => { message.textContent = "Check the SMILES syntax."; };
  try {
    const source = document.querySelector("#smiles").value.trim();
    window.SmilesDrawer.parse(source, tree => {
      const drawer = new window.SmilesDrawer.SvgDrawer({ width: 560, height: 320 });
      drawer.draw(tree, output, "light");
      message.textContent = "Browser preview only. Chemical validation is pending.";
    }, failed);
  } catch {
    failed();
  }
}
document.querySelector("form").addEventListener("submit", event => {
  event.preventDefault();
  drawStructure();
});
drawStructure();
