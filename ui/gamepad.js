// Procedural 3D controller scene. The model is original: a matte pad built from
// extrusions and lathes, with no brand logos. Parts are addressable by id so the
// app can bind actions to them.
import * as THREE from './vendor/three.module.min.js';

const ACCENT = 0xf5b455;
const TOP = 1.15; // y of the body's top surface

/** Part catalogue: what the app shows in the panel and the 2D fallback list. */
export const PARTS = [
  { id: 'l2', label: 'L2 trigger', group: 'Shoulders', actions: [{ id: 'l2', label: 'L2' }] },
  { id: 'r2', label: 'R2 trigger', group: 'Shoulders', actions: [{ id: 'r2', label: 'R2' }] },
  { id: 'l1', label: 'L1 bumper', group: 'Shoulders', actions: [{ id: 'l1', label: 'L1' }] },
  { id: 'r1', label: 'R1 bumper', group: 'Shoulders', actions: [{ id: 'r1', label: 'R1' }] },
  { id: 'triangle', label: 'Triangle', group: 'Face buttons', actions: [{ id: 'triangle', label: 'Triangle' }] },
  { id: 'circle', label: 'Circle', group: 'Face buttons', actions: [{ id: 'circle', label: 'Circle' }] },
  { id: 'cross', label: 'Cross', group: 'Face buttons', actions: [{ id: 'cross', label: 'Cross' }] },
  { id: 'square', label: 'Square', group: 'Face buttons', actions: [{ id: 'square', label: 'Square' }] },
  { id: 'dpad_up', label: 'D-pad up', group: 'D-pad', actions: [{ id: 'dpad_up', label: 'D-pad up' }] },
  { id: 'dpad_down', label: 'D-pad down', group: 'D-pad', actions: [{ id: 'dpad_down', label: 'D-pad down' }] },
  { id: 'dpad_left', label: 'D-pad left', group: 'D-pad', actions: [{ id: 'dpad_left', label: 'D-pad left' }] },
  { id: 'dpad_right', label: 'D-pad right', group: 'D-pad', actions: [{ id: 'dpad_right', label: 'D-pad right' }] },
  { id: 'left_stick', label: 'Left stick', group: 'Sticks', actions: stickActions('left') },
  { id: 'right_stick', label: 'Right stick', group: 'Sticks', actions: stickActions('right') },
  { id: 'create', label: 'Create', group: 'System', actions: [{ id: 'create', label: 'Create' }] },
  { id: 'options', label: 'Options', group: 'System', actions: [{ id: 'options', label: 'Options' }] },
  { id: 'ps', label: 'Home button', group: 'System', actions: [{ id: 'ps', label: 'Home' }] },
  { id: 'touchpad', label: 'Touchpad', group: 'System', actions: [], note: 'Not available on the virtual pad.' },
];

function stickActions(side) {
  const press = side === 'left' ? 'l3' : 'r3';
  return [
    ...['up', 'left', 'down', 'right'].map((d) => ({ id: `${side}_stick_${d}`, label: 'Tilt ' + d })),
    { id: press, label: `Press (${press.toUpperCase()})` },
  ];
}

export function isWebGLAvailable() {
  try {
    const c = document.createElement('canvas');
    return !!(c.getContext('webgl2') || c.getContext('webgl'));
  } catch {
    return false;
  }
}

/* ---------- geometry helpers ---------- */

function roundedRect(w, h, r) {
  const x = -w / 2, y = -h / 2;
  const s = new THREE.Shape();
  s.moveTo(x + r, y);
  s.lineTo(x + w - r, y);
  s.quadraticCurveTo(x + w, y, x + w, y + r);
  s.lineTo(x + w, y + h - r);
  s.quadraticCurveTo(x + w, y + h, x + w - r, y + h);
  s.lineTo(x + r, y + h);
  s.quadraticCurveTo(x, y + h, x, y + h - r);
  s.lineTo(x, y + r);
  s.quadraticCurveTo(x, y, x + r, y);
  return s;
}

/** Extrusion lying in the XZ plane, sitting on y=0, rising to depth + 2*bevel. */
function slab(shape, depth, bevel = 0.04) {
  const g = new THREE.ExtrudeGeometry(shape, {
    depth, bevelEnabled: true, bevelThickness: bevel, bevelSize: bevel,
    bevelSegments: 4, curveSegments: 24,
  });
  g.rotateX(-Math.PI / 2);
  g.translate(0, bevel, 0);
  return g;
}

/** Body outline in world (x, z); shape y is -z after the slab's rotation. */
function bodyShape() {
  const P = (x, z) => new THREE.Vector2(x, -z);
  const s = new THREE.Shape();
  const c = (a, b, e) => s.bezierCurveTo(a.x, a.y, b.x, b.y, e.x, e.y);
  const m = P(-3.2, -2.55);
  s.moveTo(m.x, m.y);
  c(P(-1.5, -2.85), P(1.5, -2.85), P(3.2, -2.55));
  c(P(4.6, -2.35), P(5.4, -1.2), P(5.4, 0.3));
  c(P(5.4, 1.8), P(5.0, 3.2), P(4.4, 3.7));
  c(P(3.8, 4.2), P(3.0, 4.0), P(2.8, 3.3));
  c(P(2.6, 2.6), P(1.5, 2.3), P(0, 2.3));
  c(P(-1.5, 2.3), P(-2.6, 2.6), P(-2.8, 3.3));
  c(P(-3.0, 4.0), P(-3.8, 4.2), P(-4.4, 3.7));
  c(P(-5.0, 3.2), P(-5.4, 1.8), P(-5.4, 0.3));
  c(P(-5.4, -1.2), P(-4.6, -2.35), P(-3.2, -2.55));
  return s;
}

function glyphTexture(kind, color) {
  const c = document.createElement('canvas');
  c.width = c.height = 128;
  const g = c.getContext('2d');
  g.strokeStyle = color;
  g.lineWidth = 11;
  g.lineJoin = g.lineCap = 'round';
  g.beginPath();
  if (kind === 'circle') g.arc(64, 64, 34, 0, Math.PI * 2);
  else if (kind === 'square') g.rect(32, 32, 64, 64);
  else if (kind === 'triangle') { g.moveTo(64, 26); g.lineTo(100, 90); g.lineTo(28, 90); g.closePath(); }
  else { g.moveTo(34, 34); g.lineTo(94, 94); g.moveTo(94, 34); g.lineTo(34, 94); }
  g.stroke();
  const t = new THREE.CanvasTexture(c);
  t.colorSpace = THREE.SRGBColorSpace;
  t.anisotropy = 4;
  return t;
}

function blobShadowTexture() {
  const c = document.createElement('canvas');
  c.width = c.height = 256;
  const g = c.getContext('2d');
  const grad = g.createRadialGradient(128, 128, 10, 128, 128, 126);
  grad.addColorStop(0, 'rgba(0,0,0,0.75)');
  grad.addColorStop(0.55, 'rgba(0,0,0,0.3)');
  grad.addColorStop(1, 'rgba(0,0,0,0)');
  g.fillStyle = grad;
  g.fillRect(0, 0, 256, 256);
  return new THREE.CanvasTexture(c);
}

/** Small studio-like environment so matte plastic gets soft reflections. */
function makeEnvironment(renderer) {
  const env = new THREE.Scene();
  const dome = new THREE.Mesh(
    new THREE.SphereGeometry(30, 24, 12),
    new THREE.MeshBasicMaterial({ color: 0x1a212c, side: THREE.BackSide }),
  );
  env.add(dome);
  const box = (w, h, color, x, y, z) => {
    const m = new THREE.Mesh(new THREE.PlaneGeometry(w, h), new THREE.MeshBasicMaterial({ color, side: THREE.DoubleSide }));
    m.position.set(x, y, z);
    m.lookAt(0, 0, 0);
    env.add(m);
  };
  box(18, 10, 0xdfe8f5, 6, 14, 8);
  box(8, 14, 0x8fb0e0, -16, 5, -6);
  box(12, 4, 0xffe2b8, 0, 3, -18);
  const pm = new THREE.PMREMGenerator(renderer);
  const tex = pm.fromScene(env, 0.04).texture;
  pm.dispose();
  env.traverse((o) => { o.geometry?.dispose(); o.material?.dispose(); });
  return tex;
}

/* ---------- the controller ---------- */

function buildController() {
  const root = new THREE.Group();
  const parts = new Map();
  const hitMeshes = [];

  const mk = (color, rough = 0.6, metal = 0.05) =>
    new THREE.MeshStandardMaterial({ color, roughness: rough, metalness: metal, emissive: ACCENT, emissiveIntensity: 0 });

  // Static body.
  const bodyMat = mk(0x2b323d, 0.6, 0.04);
  const body = new THREE.Mesh(slab(bodyShape(), 0.55, 0.3), bodyMat);
  body.castShadow = body.receiveShadow = true;
  root.add(body);
  // A slightly lighter top plate gives the shell some depth.
  const plate = new THREE.Mesh(slab(roundedRect(8.4, 3.2, 1.2), 0.02, 0.03), mk(0x313945, 0.5, 0.05));
  plate.position.set(0, TOP - 0.02, -0.6);
  plate.receiveShadow = true;
  root.add(plate);

  /** Registers a part: a group at (x, y, z) whose meshes are clickable. */
  function part(id, x, z, anchor, y = TOP) {
    const group = new THREE.Group();
    group.position.set(x, y, z);
    root.add(group);
    const p = { id, group, mats: [], halo: null, glow: 0, goal: 0,
      anchor: new THREE.Vector3(x, TOP + 0.3, z).add(new THREE.Vector3(...anchor)) };
    parts.set(id, p);
    return {
      p,
      add(geometry, material, pos = [0, 0, 0], rot = [0, 0, 0], hit = true) {
        const mesh = new THREE.Mesh(geometry, material);
        mesh.position.set(...pos);
        mesh.rotation.set(...rot);
        mesh.castShadow = mesh.receiveShadow = true;
        if (hit) { mesh.userData.partId = id; hitMeshes.push(mesh); }
        if (material.emissive && !p.mats.includes(material)) p.mats.push(material);
        group.add(mesh);
        return mesh;
      },
      halo(radius, pos = [0, 0.09, 0]) {
        const m = new THREE.Mesh(
          new THREE.RingGeometry(radius, radius + 0.13, 48),
          new THREE.MeshBasicMaterial({ color: ACCENT, transparent: true, opacity: 0, depthWrite: false }),
        );
        m.rotation.x = -Math.PI / 2;
        m.position.set(...pos);
        group.add(m);
        p.halo = m;
      },
    };
  }

  // Face buttons: cap + flat glyph.
  const capProfile = [[0, 0], [0.4, 0], [0.43, 0.08], [0.41, 0.17], [0.34, 0.22], [0, 0.23]]
    .map(([r, h]) => new THREE.Vector2(r, h));
  const capGeo = new THREE.LatheGeometry(capProfile, 40);
  const faces = [
    ['triangle', 0, -1, '#46c28e'], ['circle', 1, 0, '#e8575f'],
    ['cross', 0, 1, '#5b8def'], ['square', -1, 0, '#d98ac0'],
  ];
  for (const [id, dx, dz, color] of faces) {
    const b = part(id, 3.25 + dx * 0.98, -0.75 + dz * 0.98, [dx * 0.78, 0, dz * 0.72]);
    b.add(capGeo, mk(0x161b22, 0.5, 0.1));
    const glyph = new THREE.Mesh(
      new THREE.PlaneGeometry(0.62, 0.62),
      new THREE.MeshBasicMaterial({ map: glyphTexture(id, color), transparent: true, depthWrite: false }),
    );
    glyph.rotation.x = -Math.PI / 2;
    glyph.position.y = 0.235;
    b.p.group.add(glyph);
    b.halo(0.5);
  }

  // D-pad: recessed well, hub, four arms with tiny arrow marks.
  const dc = new THREE.Vector3(-3.25, TOP, -0.75);
  const well = new THREE.Mesh(new THREE.CylinderGeometry(1.2, 1.2, 0.04, 48), mk(0x14181e, 0.8));
  well.position.set(dc.x, dc.y + 0.01, dc.z);
  well.receiveShadow = true;
  root.add(well);
  const armGeo = slab(roundedRect(0.66, 0.82, 0.16), 0.14, 0.05);
  const arrowGeo = new THREE.ShapeGeometry(new THREE.Shape([
    new THREE.Vector2(0, 0.14), new THREE.Vector2(0.13, -0.08), new THREE.Vector2(-0.13, -0.08)]));
  const arms = [['dpad_up', 0, -1], ['dpad_right', 1, 0], ['dpad_down', 0, 1], ['dpad_left', -1, 0]];
  for (const [id, dx, dz] of arms) {
    const b = part(id, dc.x + dx * 0.62, dc.z + dz * 0.62, [dx * 0.95, 0, dz * 0.8]);
    const mat = mk(0x1d232c, 0.5, 0.1);
    b.add(armGeo, mat, [0, 0.0, 0], [0, dx ? Math.PI / 2 : 0, 0]);
    const arrow = new THREE.Mesh(arrowGeo, new THREE.MeshBasicMaterial({ color: 0x66727f }));
    arrow.rotation.order = 'YXZ'; // lay flat, then turn to point away from the hub
    arrow.rotation.set(-Math.PI / 2, Math.atan2(-dx, -dz), 0);
    arrow.position.set(dx * 0.1, 0.275, dz * 0.1);
    b.p.group.add(arrow);
  }
  const hub = new THREE.Mesh(new THREE.CylinderGeometry(0.45, 0.45, 0.2, 32), mk(0x1d232c, 0.5, 0.1));
  hub.position.set(dc.x, dc.y + 0.1, dc.z);
  hub.castShadow = true;
  root.add(hub);

  // Sticks: dark well, a neck rising from it, and a raised cap with a dished top
  // and a ring of small grip bumps that catches the key light.
  const capProfile2 = [[0, 0.52], [0.28, 0.54], [0.5, 0.61], [0.63, 0.68], [0.7, 0.68], [0.75, 0.62], [0.76, 0.46], [0.7, 0.38], [0.5, 0.34], [0, 0.32]]
    .map(([r, h]) => new THREE.Vector2(r, h))
    .reverse(); // bottom to top so the lathe's faces point outward
  const stickGeo = new THREE.LatheGeometry(capProfile2, 64);
  const neckGeo = new THREE.CylinderGeometry(0.3, 0.38, 0.4, 32);
  const bumpGeo = new THREE.SphereGeometry(0.07, 10, 8);
  const BUMPS = 28;
  for (const [id, sx] of [['left_stick', -1.95], ['right_stick', 1.95]]) {
    const b = part(id, sx, 1.1, [0, 0, 1.45]);
    const well = new THREE.Mesh(new THREE.CylinderGeometry(1.0, 1.02, 0.12, 56), mk(0x11151a, 0.8));
    well.position.set(sx, TOP + 0.01, 1.1);
    well.receiveShadow = true;
    root.add(well);
    const capMat = mk(0x5b6676, 0.45, 0.05);
    capMat.side = THREE.DoubleSide; // the dished top must render from any lathe winding
    b.add(neckGeo, mk(0x1b2128, 0.7), [0, 0.2, 0]);
    b.add(stickGeo, capMat);
    // Grip ring: bumps around the cap's rim, not pickable on their own.
    const bumps = new THREE.InstancedMesh(bumpGeo, capMat, BUMPS);
    const m4 = new THREE.Matrix4();
    for (let i = 0; i < BUMPS; i++) {
      const a = (i / BUMPS) * Math.PI * 2;
      m4.makeTranslation(Math.cos(a) * 0.74, 0.55, Math.sin(a) * 0.74);
      bumps.setMatrixAt(i, m4);
    }
    bumps.castShadow = true;
    b.p.group.add(bumps);
    b.halo(1.02, [0, 0.1, 0]);
  }

  // Shoulders: bumpers sit on the edge, triggers hang behind them, angled up.
  for (const [side, sx] of [['l', -1], ['r', 1]]) {
    const bump = part(side + '1', sx * 3.5, -2.95, [sx * 1.15, 0, -0.1], 0.82);
    bump.add(slab(roundedRect(2.5, 0.78, 0.3), 0.2, 0.06), mk(0x363f4b, 0.5, 0.1), [0, 0, 0], [0, sx * -0.12, 0]);
    const trig = part(side + '2', sx * 3.75, -3.5, [sx * 1.0, 0, -0.35], 0.5);
    trig.add(slab(roundedRect(2.1, 1.0, 0.4), 0.28, 0.1), mk(0x252c36, 0.55, 0.08), [0, 0, 0], [-0.55, sx * -0.12, 0]);
  }

  // Create / Options pills.
  const pillGeo = slab(roundedRect(0.62, 0.24, 0.12), 0.06, 0.04);
  for (const [id, sx] of [['create', -1], ['options', 1]]) {
    const b = part(id, sx * 2.45, -2.05, [sx * 0.2, 0, -0.5]);
    b.add(pillGeo, mk(0x39424e, 0.45, 0.1), [0, 0, 0], [0, sx * 0.5, 0]);
    b.halo(0.42, [0, 0.14, 0]);
    b.p.halo.scale.set(1.0, 1.0, 0.55);
  }

  // Home button: plain disc with a neutral ring, no logo.
  const home = part('ps', 0, 1.0, [0, 0, 0.75]);
  home.add(new THREE.CylinderGeometry(0.4, 0.42, 0.16, 40), mk(0x12161c, 0.4, 0.2), [0, 0.08, 0]);
  const ringMark = new THREE.Mesh(new THREE.RingGeometry(0.17, 0.22, 32), new THREE.MeshBasicMaterial({ color: 0x8793a3 }));
  ringMark.rotation.x = -Math.PI / 2;
  ringMark.position.y = 0.165;
  home.p.group.add(ringMark);
  home.halo(0.5, [0, 0.03, 0]);

  // Touchpad.
  const pad = part('touchpad', 0, -1.35, [0, 0, -1.05]);
  pad.add(slab(roundedRect(3.0, 1.5, 0.28), 0.04, 0.03), mk(0x2e3641, 0.38, 0.12));

  return { root, parts, hitMeshes };
}

/* ---------- scene + interaction ---------- */

/**
 * Mounts the 3D controller into `container`.
 * Throws if WebGL is unavailable. Returns { setBadges, select, resetView, dispose }.
 */
export function createGamepad(container, { onSelect = () => {}, onHover = () => {} } = {}) {
  const renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true, powerPreference: 'high-performance' });
  renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
  renderer.shadowMap.enabled = true;
  renderer.shadowMap.type = THREE.PCFSoftShadowMap;
  renderer.toneMapping = THREE.ACESFilmicToneMapping;
  renderer.toneMappingExposure = 1.05;
  const canvas = renderer.domElement;
  canvas.className = 'gp-canvas';
  canvas.setAttribute('role', 'img');
  canvas.setAttribute('aria-label', '3D controller. Choose a control from the parts list to edit its bindings.');
  container.prepend(canvas);

  const overlay = document.createElement('div');
  overlay.className = 'gp-badges';
  container.append(overlay);

  const scene = new THREE.Scene();
  scene.environment = makeEnvironment(renderer);
  scene.environmentIntensity = 0.9;
  scene.add(new THREE.HemisphereLight(0x9fb4d6, 0x0b0e13, 0.75));
  const key = new THREE.DirectionalLight(0xfff3e2, 2.6);
  key.position.set(4, 10, 6);
  key.castShadow = true;
  key.shadow.mapSize.set(2048, 2048);
  Object.assign(key.shadow.camera, { left: -8, right: 8, top: 8, bottom: -8, near: 1, far: 30 });
  key.shadow.bias = -0.0004;
  key.shadow.normalBias = 0.03;
  key.shadow.radius = 4;
  scene.add(key);
  const rim = new THREE.DirectionalLight(0x9db8e8, 1.3);
  rim.position.set(-7, 4, -8);
  scene.add(rim);

  const { root, parts, hitMeshes } = buildController();
  const rig = new THREE.Group(); // idle float moves the rig, not the shadow
  rig.add(root);
  scene.add(rig);

  const blob = new THREE.Mesh(
    new THREE.PlaneGeometry(15, 11),
    new THREE.MeshBasicMaterial({ map: blobShadowTexture(), transparent: true, opacity: 0.8, depthWrite: false }),
  );
  blob.rotation.x = -Math.PI / 2;
  blob.position.set(0, -0.9, 0.5);
  scene.add(blob);

  const camera = new THREE.PerspectiveCamera(30, 1, 0.1, 100);
  const target = new THREE.Vector3(0, 0.3, 0.2);
  const view = { az: 0, el: 1.05, zoom: 1, tAz: 0, tEl: 1.05, tZoom: 1, fit: 18 };
  const DEFAULT = { az: 0, el: 1.05, zoom: 1 };
  const reduceMotion = window.matchMedia('(prefers-reduced-motion: reduce)');

  let hoverId = null;
  let selectedId = null;
  let raf = 0;
  let disposed = false;
  let width = 0;
  let height = 0;

  const badgeEls = new Map();
  for (const p of parts.values()) {
    const el = document.createElement('span');
    el.className = 'gp-badge';
    el.hidden = true;
    overlay.append(el);
    badgeEls.set(p.id, el);
  }

  function resize() {
    const w = container.clientWidth, h = container.clientHeight;
    if (!w || !h) return;
    width = w; height = h;
    renderer.setSize(w, h, false);
    canvas.style.width = w + 'px';
    canvas.style.height = h + 'px';
    camera.aspect = w / h;
    // Distance at which the ~11-unit-wide pad fits the frame in both dimensions (with room for the badges).
    const tan = Math.tan(THREE.MathUtils.degToRad(camera.fov / 2));
    view.fit = 1.14 * Math.max(12.8 / (2 * tan * camera.aspect), 8.5 / (2 * tan) * 0.9);
    camera.updateProjectionMatrix();
  }
  const ro = new ResizeObserver(resize);
  ro.observe(container);
  resize();

  function placeCamera() {
    const d = view.fit * view.zoom;
    camera.position.set(
      target.x + d * Math.sin(view.az) * Math.cos(view.el),
      target.y + d * Math.sin(view.el),
      target.z + d * Math.cos(view.az) * Math.cos(view.el),
    );
    camera.lookAt(target);
  }

  /* picking */
  const ray = new THREE.Raycaster();
  const ndc = new THREE.Vector2();
  function pick(ev) {
    const r = canvas.getBoundingClientRect();
    ndc.set(((ev.clientX - r.left) / r.width) * 2 - 1, -((ev.clientY - r.top) / r.height) * 2 + 1);
    ray.setFromCamera(ndc, camera);
    const hit = ray.intersectObjects(hitMeshes, false)[0];
    return hit ? hit.object.userData.partId : null;
  }

  function setHover(id) {
    if (id === hoverId) return;
    hoverId = id;
    canvas.style.cursor = id ? 'pointer' : 'grab';
    onHover(id);
  }

  /* drag to orbit, click to select */
  let down = null;
  canvas.style.cursor = 'grab';
  canvas.addEventListener('pointerdown', (ev) => {
    if (ev.button !== 0) return;
    canvas.setPointerCapture(ev.pointerId);
    down = { x: ev.clientX, y: ev.clientY, moved: false, id: ev.pointerId };
  });
  canvas.addEventListener('pointermove', (ev) => {
    if (!down) { setHover(pick(ev)); return; }
    const dx = ev.clientX - down.x, dy = ev.clientY - down.y;
    if (!down.moved && Math.hypot(dx, dy) < 4) return;
    down.moved = true;
    canvas.style.cursor = 'grabbing';
    view.tAz = THREE.MathUtils.clamp(view.tAz - dx * 0.006, -1.1, 1.1);
    view.tEl = THREE.MathUtils.clamp(view.tEl + dy * 0.005, 0.4, 1.4);
    down.x = ev.clientX; down.y = ev.clientY;
  });
  const endPointer = (ev) => {
    if (!down) return;
    const wasClick = !down.moved && ev.type === 'pointerup';
    down = null;
    canvas.style.cursor = hoverId ? 'pointer' : 'grab';
    if (wasClick) onSelect(pick(ev));
  };
  canvas.addEventListener('pointerup', endPointer);
  canvas.addEventListener('pointercancel', endPointer);
  canvas.addEventListener('pointerleave', () => { if (!down) setHover(null); });
  canvas.addEventListener('dblclick', () => resetView());
  canvas.addEventListener('wheel', (ev) => {
    ev.preventDefault();
    view.tZoom = THREE.MathUtils.clamp(view.tZoom * Math.exp(ev.deltaY * 0.0012), 0.5, 1.25);
  }, { passive: false });

  function resetView() {
    Object.assign(view, { tAz: DEFAULT.az, tEl: DEFAULT.el, tZoom: DEFAULT.zoom });
  }

  /* badges: HTML overlay projected from each part's 3D anchor, then nudged apart */
  const tmp = new THREE.Vector3();
  const project = (v) => {
    tmp.copy(v);
    root.localToWorld(tmp);
    tmp.project(camera);
    return { x: ((tmp.x + 1) / 2) * width, y: ((1 - tmp.y) / 2) * height };
  };
  // Candidate nudges tried in order; the first has zero cost when nothing collides.
  const NUDGES = [[0, 0], [0, -26], [0, 26], [-44, 0], [44, 0], [-40, -26], [40, -26], [-40, 26], [40, 26], [0, -52], [0, 52]];
  const overlap = (a, b, pad = 3) =>
    Math.max(0, Math.min(a.x1, b.x1) - Math.max(a.x0, b.x0) + pad) > 0 &&
    Math.max(0, Math.min(a.y1, b.y1) - Math.max(a.y0, b.y0) + pad) > 0;

  function updateBadges() {
    const centres = new Map();
    for (const p of parts.values()) centres.set(p.id, project(p.group.position));
    const placed = [];
    // Selected/hovered badges claim their spot first so they never jump.
    const order = [...parts.values()].sort((a, b) =>
      (b.id === selectedId) - (a.id === selectedId) || (b.id === hoverId) - (a.id === hoverId));
    for (const p of order) {
      const el = badgeEls.get(p.id);
      if (el.hidden) continue;
      if (!el._w) { el._w = el.offsetWidth; el._h = el.offsetHeight; }
      const base = project(p.anchor);
      const hw = el._w / 2, hh = el._h / 2;
      let best = null;
      for (const [nx, ny] of NUDGES) {
        const x = Math.min(width - hw - 2, Math.max(hw + 2, base.x + nx));
        const y = Math.min(height - hh - 2, Math.max(hh + 2, base.y + ny));
        const box = { x0: x - hw, x1: x + hw, y0: y - hh, y1: y + hh };
        let cost = Math.hypot(nx, ny) * 0.05;
        for (const o of placed) if (overlap(box, o)) cost += 100;
        // Keep clear of other parts' centres (their bodies are ~18px around them).
        for (const [id, c] of centres) {
          if (id === p.id) continue;
          if (c.x > box.x0 - 16 && c.x < box.x1 + 16 && c.y > box.y0 - 16 && c.y < box.y1 + 16) cost += 40;
        }
        if (!best || cost < best.cost) best = { x, y, cost, box };
        if (cost < 1) break;
      }
      placed.push(best.box);
      el.style.transform = `translate(${best.x}px, ${best.y}px) translate(-50%, -50%)`;
      el.classList.toggle('is-hover', p.id === hoverId);
      el.classList.toggle('is-selected', p.id === selectedId);
    }
  }

  const clock = new THREE.Clock();
  function frame() {
    raf = requestAnimationFrame(frame);
    if (!width) return;
    const t = clock.getElapsedTime();
    const k = reduceMotion.matches ? 1 : 0.14;
    view.az += (view.tAz - view.az) * k;
    view.el += (view.tEl - view.el) * k;
    view.zoom += (view.tZoom - view.zoom) * k;
    placeCamera();
    if (!reduceMotion.matches) {
      rig.position.y = Math.sin(t * 1.1) * 0.07;
      rig.rotation.z = Math.sin(t * 0.7) * 0.012;
      rig.rotation.x = Math.sin(t * 0.9 + 1) * 0.01;
    }
    for (const p of parts.values()) {
      p.goal = p.id === selectedId ? (p.id === hoverId ? 0.22 : 0.16) : p.id === hoverId ? 0.1 : 0;
      p.glow += (p.goal - p.glow) * 0.25;
      for (const m of p.mats) m.emissiveIntensity = p.halo ? p.glow * 0.12 : p.glow * 1.8;
      if (p.halo) p.halo.material.opacity = Math.min(1, p.glow * 6);
    }
    updateBadges();
    renderer.render(scene, camera);
  }
  placeCamera();
  frame();

  return {
    /** map: partId -> array of short key labels; empty/missing hides the badge. */
    setBadges(map) {
      for (const [id, el] of badgeEls) {
        const keys = map[id] || [];
        el.hidden = keys.length === 0;
        el._w = 0; // re-measure after the content changes
        el.replaceChildren(...keys.slice(0, 5).map((k) => {
          const kbd = document.createElement('kbd');
          kbd.textContent = k;
          return kbd;
        }), ...(keys.length > 5 ? [Object.assign(document.createElement('span'), { textContent: `+${keys.length - 5}` })] : []));
      }
    },
    select(id) { selectedId = parts.has(id) ? id : null; },
    resetView,
    dispose() {
      if (disposed) return;
      disposed = true;
      cancelAnimationFrame(raf);
      ro.disconnect();
      scene.traverse((o) => {
        o.geometry?.dispose();
        for (const m of [].concat(o.material || [])) { m.map?.dispose(); m.dispose(); }
      });
      scene.environment?.dispose();
      renderer.dispose();
      canvas.remove();
      overlay.remove();
    },
  };
}
