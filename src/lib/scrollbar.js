// Svelte action: a thin scrollbar drawn by the app, so it looks the same in
// every webview (native scrollbar styling differs between engines).
// The scrolling element's parent hosts the bar.
const ARROW = 15; // height of each arrow button, matches app.css

export function scrollbar(node) {
  const host = node.parentElement;
  if (getComputedStyle(host).position === "static") host.style.position = "relative";
  node.dataset.ownScroll = "";

  const track = document.createElement("div");
  track.className = "sb-track";
  track.setAttribute("aria-hidden", "true");
  const part = (name) => {
    const el = document.createElement("div");
    el.className = name;
    return el;
  };
  const up = part("sb-arrow sb-up");
  const rail = part("sb-rail");
  const down = part("sb-arrow sb-down");
  const thumb = part("sb-thumb");
  rail.append(thumb);
  track.append(up, rail, down);
  host.append(track);

  let railHeight = 0;
  let thumbHeight = 0;
  function update() {
    const { scrollTop, scrollHeight, clientHeight, offsetTop, offsetLeft, offsetWidth } = node;
    const range = scrollHeight - clientHeight;
    track.hidden = range <= 0;
    if (range <= 0) return;
    track.style.top = `${offsetTop}px`;
    track.style.left = `${offsetLeft + offsetWidth - 10}px`;
    track.style.height = `${clientHeight}px`;
    railHeight = Math.max(0, clientHeight - 2 * ARROW);
    thumbHeight = Math.min(railHeight, Math.max(24, (railHeight * clientHeight) / scrollHeight));
    thumb.style.height = `${thumbHeight}px`;
    thumb.style.transform = `translateY(${(scrollTop / range) * (railHeight - thumbHeight)}px)`;
  }

  // Scroll distance per pixel of thumb travel.
  const ratio = () => (node.scrollHeight - node.clientHeight) / Math.max(1, railHeight - thumbHeight);

  let drag = null;
  // Arrows step once on press, then repeat while held.
  let delay, repeat;
  const release = () => {
    clearTimeout(delay);
    clearInterval(repeat);
  };
  function hold(button, step) {
    button.addEventListener("pointerdown", (e) => {
      if (e.button !== 0) return;
      e.preventDefault();
      button.setPointerCapture(e.pointerId);
      node.scrollTop += step;
      delay = setTimeout(() => (repeat = setInterval(() => (node.scrollTop += step), 50)), 300);
    });
    button.addEventListener("pointerup", release);
    button.addEventListener("pointercancel", release);
  }
  hold(up, -40);
  hold(down, 40);

  rail.addEventListener("pointerdown", (e) => {
    if (e.button !== 0) return;
    e.preventDefault();
    if (e.target !== thumb) {
      // Click on the track: centre the thumb on the pointer.
      const y = e.clientY - rail.getBoundingClientRect().top - thumbHeight / 2;
      node.scrollTop = y * ratio();
    }
    drag = { y: e.clientY, top: node.scrollTop };
    track.setPointerCapture(e.pointerId);
    track.classList.add("dragging");
  });
  track.addEventListener("pointermove", (e) => {
    if (drag) node.scrollTop = drag.top + (e.clientY - drag.y) * ratio();
  });
  const stop = () => {
    drag = null;
    track.classList.remove("dragging");
  };
  track.addEventListener("pointerup", stop);
  track.addEventListener("pointercancel", stop);
  track.addEventListener("wheel", (e) => (node.scrollTop += e.deltaY), { passive: true });

  node.addEventListener("scroll", update, { passive: true });
  // Images and web fonts change the scroll height after they load.
  node.addEventListener("load", update, true);
  document.fonts?.ready.then(update);
  const resize = new ResizeObserver(update);
  resize.observe(node);
  const mutation = new MutationObserver(update);
  mutation.observe(node, { childList: true, subtree: true });
  update();

  return {
    destroy() {
      resize.disconnect();
      mutation.disconnect();
      release();
      node.removeEventListener("scroll", update);
      node.removeEventListener("load", update, true);
      track.remove();
    },
  };
}
