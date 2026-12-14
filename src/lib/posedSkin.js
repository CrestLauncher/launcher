// Posed still images for the skin grid. One hidden skinview3d viewer is
// shared by all cards (browsers cap the number of live WebGL contexts),
// so renders are queued and each result is cached as a PNG data URL.

const WIDTH = 240;
const HEIGHT = 400;
const cache = new Map();
let viewer = null;
let queue = Promise.resolve();

async function getViewer() {
  if (viewer) return viewer;
  const { SkinViewer } = await import("skinview3d");
  viewer = new SkinViewer({
    canvas: document.createElement("canvas"),
    width: WIDTH,
    height: HEIGHT,
    pixelRatio: 1,
    preserveDrawingBuffer: true,
    renderPaused: true,
  });
  viewer.zoom = 0.9;
  viewer.playerWrapper.rotation.y = -0.45; // same angle as the side preview
  const { skin } = viewer.playerObject;
  skin.leftArm.rotation.x = -0.35;
  skin.rightArm.rotation.x = 0.35;
  skin.leftLeg.rotation.x = 0.3;
  skin.rightLeg.rotation.x = -0.3;
  return viewer;
}

/** `loadTexture` resolves to the raw skin PNG as a data URL.
 *  The cache holds in-flight promises (set synchronously) so
 *  concurrent callers share one render instead of duplicating it. */
export function posedSkin(key, loadTexture) {
  const hit = cache.get(key);
  if (hit) return hit;
  // Download outside the queue so textures fetch in parallel.
  const texture = loadTexture();
  texture.catch(() => {});
  const job = queue.then(async () => {
    const tex = await texture;
    const v = await getViewer();
    await v.loadSkin(tex);
    v.render();
    return v.canvas.toDataURL("image/png");
  });
  cache.set(key, job);
  while (cache.size > 48) cache.delete(cache.keys().next().value);
  job.catch(() => {
    if (cache.get(key) === job) cache.delete(key); // allow a retry
  });
  queue = job.catch(() => {});
  return job;
}

/** Head (with hat layer) cropped from a raw skin texture, as a data URL. */
export function skinHead(texture) {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.onload = () => {
      const canvas = document.createElement("canvas");
      canvas.width = canvas.height = 116;
      const ctx = canvas.getContext("2d");
      ctx.imageSmoothingEnabled = false;
      ctx.drawImage(img, 8, 8, 8, 8, 0, 0, 116, 116);
      ctx.drawImage(img, 40, 8, 8, 8, 0, 0, 116, 116);
      resolve(canvas.toDataURL("image/png"));
    };
    img.onerror = reject;
    img.src = texture;
  });
}
