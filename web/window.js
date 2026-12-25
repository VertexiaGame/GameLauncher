document.addEventListener("contextmenu", (event) => {
  event.preventDefault();
});

const status = document.getElementById("status");
const percentage = document.getElementById("download-percentage");
const progress = document.querySelector(".progress");
const fill = progress.querySelector("rect");

window.setLauncherStatus = (message, detail, finished, percent) => {
  if (status.textContent !== message) {
    status.textContent = message;
  }
  status.title = detail;

  const downloading = percent !== null;
  percentage.hidden = !downloading;
  percentage.textContent = downloading ? `${percent}%` : "";
  progress.toggleAttribute("hidden", finished);
  progress.classList.toggle("is-determinate", downloading);
  if (downloading) {
    progress.setAttribute("aria-valuenow", percent);
    fill.setAttribute("width", (progress.width.baseVal.value * percent) / 100);
  } else {
    progress.removeAttribute("aria-valuenow");
    fill.setAttribute("width", 319);
  }
};
