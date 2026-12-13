// Svelte action: a thin scrollbar drawn by the app, so it looks the same in
// every webview (native scrollbar styling differs between engines).
// The scrolling element's parent hosts the bar.
export function scrollbar(node) {
  const host = node.parentElement;
  if (getComputedStyle(host).position === "static") host.style.position = "relative";
  node.dataset.ownScroll = "";

  const track = document.createElement("div");
  track.className = "sb-track";
  track.setAttribute("aria-hidden", "true");
  const thumb = document.createElement("div");
  thumb.className = "sb-thumb";
  track.append(thumb);
  host.append(track);

  let thumbHeight = 0;
  function update() {
    const { scrollTop, scrollHeight, clientHeight, offsetTop, offsetLeft, offsetWidth } = node;
    const range = scrollHeight - clientHeight;
    track.hidden = range <= 0;
    if (range <= 0) return;
    track.style.top = `${offsetTop}px`;
    track.style.left = `${offsetLeft + offsetWidth - 8}px`;
    track.style.height = `${clientHeight}px`;
    thumbHeight = Math.max(32, (clientHeight * clientHeight) / scrollHeight);
    thumb.style.height = `${thumbHeight}px`;
    thumb.style.transform = `translateY(${(scrollTop / range) * (clientHeight - thumbHeight)}px)`;
  }

  // Scroll distance per pixel of thumb travel.
  const ratio = () => (node.scrollHeight - node.clientHeight) / (node.clientHeight - thumbHeight);

  let drag = null;
  track.addEventListener("pointerdown", (e) => {
    if (e.button !== 0) return;
    e.preventDefault();
    if (e.target !== thumb) {
      // Click on the track: centre the thumb on the pointer.
      const y = e.clientY - track.getBoundingClientRect().top - thumbHeight / 2;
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
  const resize = new ResizeObserver(update);
  resize.observe(node);
  const mutation = new MutationObserver(update);
  mutation.observe(node, { childList: true, subtree: true });
  update();

  return {
    destroy() {
      resize.disconnect();
      mutation.disconnect();
      node.removeEventListener("scroll", update);
      track.remove();
    },
  };
}
