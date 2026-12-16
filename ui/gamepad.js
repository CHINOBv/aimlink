// Procedural 3D controller scene. The model is original: a matte pad built from
// extrusions and lathes, with no brand logos. Parts are addressable by id so the
// app can bind actions to them.
import * as THREE from './vendor/three.module.min.js';

const ACCENT = 0xf5b455;
const TOP = 1.2; // y of the shell's flat top
const SURF = TOP + 0.08; // y of the dark facing the controls sit on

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

/** Gentle dome of the top surface, in world units of height at (x, z); zero at the rim. */
const dome = (x, z) => 0.09 * Math.max(0, 1 - (x / 5.2) ** 2 - ((z + 0.3) / 3.3) ** 2);

/**
 * Extrusion lying in the XZ plane, sitting on y=0, rising to depth + 2*bevel.
 * opts.offset grows the outline, opts.dome = weight(y) -> 0..1 bulges the top by `dome`.
 */
function slab(shape, depth, bevel = 0.04, segments = 4, opts = {}) {
  const g = new THREE.ExtrudeGeometry(shape, {
    depth, bevelEnabled: true, bevelThickness: bevel, bevelSize: bevel, bevelOffset: opts.offset || 0,
    bevelSegments: segments, curveSegments: 32,
  });
  g.rotateX(-Math.PI / 2);
  g.translate(0, bevel, 0);
  return segments >= 6 ? smoothNormals(g, opts) : g;
}

/**
 * ExtrudeGeometry shades each face flat; weld coincident vertices so rounded bevels read smooth.
 * With opts.dome the mesh is also subdivided so the top can be bent.
 */
function smoothNormals(g, opts = {}) {
  const key = new Map();
  const src = g.attributes.position;
  let pos = [];
  let index = [];
  for (let i = 0; i < src.count; i++) {
    const k = `${src.getX(i).toFixed(4)},${src.getY(i).toFixed(4)},${src.getZ(i).toFixed(4)}`;
    if (!key.has(k)) { key.set(k, pos.length / 3); pos.push(src.getX(i), src.getY(i), src.getZ(i)); }
    index.push(key.get(k));
  }
  if (opts.dome) {
    for (let n = 0; n < (opts.subdivide || 3); n++) {
      const cache = new Map();
      const mid = (a, b) => {
        const k = a < b ? `${a}_${b}` : `${b}_${a}`;
        let m = cache.get(k);
        if (m === undefined) {
          m = pos.length / 3;
          pos.push((pos[a * 3] + pos[b * 3]) / 2, (pos[a * 3 + 1] + pos[b * 3 + 1]) / 2, (pos[a * 3 + 2] + pos[b * 3 + 2]) / 2);
          cache.set(k, m);
        }
        return m;
      };
      const out = [];
      for (let i = 0; i < index.length; i += 3) {
        const [a, b, c] = [index[i], index[i + 1], index[i + 2]];
        const ab = mid(a, b), bc = mid(b, c), ca = mid(c, a);
        out.push(a, ab, ca, ab, b, bc, ca, bc, c, ab, bc, ca);
      }
      index = out;
    }
    for (let i = 0; i < pos.length; i += 3) pos[i + 1] += dome(pos[i], pos[i + 2]) * opts.dome(pos[i + 1]);
  }
  const out = new THREE.BufferGeometry();
  out.setAttribute('position', new THREE.Float32BufferAttribute(pos, 3));
  out.setIndex(index);
  out.computeVertexNormals();
  g.dispose();
  return out;
}

/**
 * Mirror-symmetric outline. `start` is the top centre (x=0) and `right` the bezier
 * segments [c1, c2, end] running clockwise to the bottom centre; the left half is the mirror.
 * Points are world (x, z); a shape's y is -z after the slab's rotation.
 */
function mirroredOutline(start, right) {
  const P = ([x, z]) => new THREE.Vector2(x, -z);
  const M = ([x, z]) => new THREE.Vector2(-x, -z);
  const s = new THREE.Shape();
  const p0 = P(start);
  s.moveTo(p0.x, p0.y);
  for (const [a, b, e] of right) s.bezierCurveTo(...P(a).toArray(), ...P(b).toArray(), ...P(e).toArray());
  for (let i = right.length - 1; i >= 0; i--) {
    const [a, b] = right[i];
    const from = i > 0 ? right[i - 1][2] : start;
    s.bezierCurveTo(...M(b).toArray(), ...M(a).toArray(), ...M(from).toArray());
  }
  return s;
}

/** Upper shell: one wide rounded form. The grips are tubes that blend into it. */
const bodyShape = () => mirroredOutline([0, -2.55], [
  [[1.9, -2.6], [3.6, -2.5], [4.3, -2.0]],
  [[4.8, -1.5], [4.8, -0.2], [4.6, 0.8]],
  [[4.5, 1.5], [3.9, 2.05], [3.0, 2.15]],
  [[2.0, 2.25], [1.0, 1.85], [0, 1.85]],
]);

/** Dark centre facing that holds the touchpad, sticks and buttons. */
const panelShape = () => mirroredOutline([0, -2.25], [
  [[1.9, -2.25], [3.4, -2.2], [4.0, -1.8]],
  [[4.45, -1.4], [4.45, -0.2], [4.25, 0.7]],
  [[4.05, 1.3], [3.4, 1.75], [2.5, 1.8]],
  [[1.6, 1.85], [0.8, 1.5], [0, 1.5]],
]);

/**
 * Organic tube along a smooth path with a per-section elliptical profile, rounded at the end.
 * `size(t)` returns [half-width, half-height]; width runs sideways, height along world up.
 */
function organicTube(points, size, { rings = 72, sides = 28, endCap = 0.1, startCap = 0 } = {}) {
  const curve = new THREE.CatmullRomCurve3(points, false, 'centripetal');
  const pos = [];
  const idx = [];
  const up = new THREE.Vector3(0, 1, 0);
  const rounded = (t) => {
    let k = 1;
    if (endCap && t > 1 - endCap) k = Math.sqrt(Math.max(0, 1 - ((t - (1 - endCap)) / endCap) ** 2));
    if (startCap && t < startCap) k = Math.min(k, Math.sqrt(Math.max(0, 1 - ((startCap - t) / startCap) ** 2)));
    return k;
  };
  for (let i = 0; i <= rings; i++) {
    const t = i / rings;
    const p = curve.getPointAt(t);
    const tan = curve.getTangentAt(t);
    const side = new THREE.Vector3().crossVectors(up, tan).normalize();
    const lift = new THREE.Vector3().crossVectors(tan, side).normalize();
    const [w, h] = size(t);
    const k = rounded(t);
    for (let j = 0; j < sides; j++) {
      const a = (j / sides) * Math.PI * 2;
      pos.push(...p.clone().addScaledVector(side, Math.cos(a) * w * k).addScaledVector(lift, Math.sin(a) * h * k).toArray());
    }
  }
  for (let i = 0; i < rings; i++) {
    for (let j = 0; j < sides; j++) {
      const a = i * sides + j, b = i * sides + (j + 1) % sides;
      const c = (i + 1) * sides + j, d = (i + 1) * sides + (j + 1) % sides;
      idx.push(a, b, c, b, d, c); // counter-clockwise seen from outside
    }
  }
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.Float32BufferAttribute(pos, 3));
  g.setIndex(idx);
  g.computeVertexNormals();
  return g;
}

function glyphTexture(kind, color) {
  const c = document.createElement('canvas');
  c.width = c.height = 128;
  const g = c.getContext('2d');
  g.strokeStyle = color;
  g.lineWidth = 9;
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
  const shell = mk(0xdcdee3, 0.55, 0.03);       // light matte outer shell
  const dark = mk(0x1c1f26, 0.5, 0.06);          // dark centre facing
  const castAll = (m) => { m.castShadow = m.receiveShadow = true; return m; };

  // Upper shell: rounded wide form, flat top at y = TOP.
  root.add(castAll(new THREE.Mesh(slab(bodyShape(), 0.2, 0.5, 12, { dome: (y) => Math.min(1, Math.max(0, (y - 0.4) / 0.8)), subdivide: 4 }), shell)));
  // Grips: long tapered tubes angling down and outward, flowing out of the shell.
  for (const sx of [-1, 1]) {
    const path = [[-3.4, 0.5, 0.6], [-4.0, 0.35, 1.9], [-4.3, -0.05, 3.0], [-4.3, -0.5, 3.85]]
      .map(([x, y, z]) => new THREE.Vector3(sx * -x, y, z));
    const grip = new THREE.Mesh(
      organicTube(path, (t) => [1.0 - 0.68 * t ** 1.1, 0.52 - 0.2 * t], { endCap: 0.16 }), shell);
    root.add(castAll(grip));
  }
  // Dark facing slightly proud of the shell.
  const panel = castAll(new THREE.Mesh(slab(panelShape(), 0.02, 0.05, 6, { dome: () => 1, subdivide: 3 }), dark));
  panel.position.y = TOP - 0.04;
  root.add(panel);
  // A slightly larger, darker-grey copy just beneath reads as the seam between shell and facing.
  const seam = castAll(new THREE.Mesh(slab(panelShape(), 0.02, 0.05, 6, { offset: 0.06, dome: () => 1, subdivide: 3 }), mk(0x6d727c, 0.6, 0.05)));
  seam.position.y = TOP - 0.07;
  root.add(seam);

  /** Registers a part: a group at (x, y, z) whose meshes are clickable. */
  function part(id, x, z, y = SURF + dome(x, z)) {
    const group = new THREE.Group();
    group.position.set(x, y, z);
    root.add(group);
    const p = { id, group, mats: [], halo: null, glow: 0, goal: 0, anchor: new THREE.Vector3() };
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

  // Face buttons: round dark caps with monochrome outlined glyphs.
  const capGeo = new THREE.LatheGeometry([[0, 0], [0.37, 0], [0.4, 0.08], [0.38, 0.16], [0.31, 0.21], [0, 0.22]]
    .map(([r, h]) => new THREE.Vector2(r, h)), 40);
  const faces = [['triangle', 0, -1], ['circle', 1, 0], ['cross', 0, 1], ['square', -1, 0]];
  for (const [id, dx, dz] of faces) {
    const b = part(id, 3.25 + dx * 0.82, -0.5 + dz * 0.82);
    b.add(capGeo, mk(0x0f1116, 0.4, 0.1));
    const glyph = new THREE.Mesh(
      new THREE.PlaneGeometry(0.58, 0.58),
      new THREE.MeshBasicMaterial({ map: glyphTexture(id, '#c9ced6'), transparent: true, depthWrite: false }),
    );
    glyph.rotation.x = -Math.PI / 2;
    glyph.position.y = 0.225;
    b.p.group.add(glyph);
    b.halo(0.48);
  }

  // D-pad: recessed cross with four separate arrow buttons.
  const dc = new THREE.Vector3(-3.3, SURF + dome(-3.3, -0.5), -0.5);
  const well = new THREE.Mesh(new THREE.CylinderGeometry(1.08, 1.08, 0.04, 48), mk(0x0d0f13, 0.8));
  well.position.set(dc.x, dc.y + 0.005, dc.z);
  well.receiveShadow = true;
  root.add(well);
  const armGeo = slab(roundedRect(0.6, 0.72, 0.16), 0.12, 0.05, 5);
  const arrowGeo = new THREE.ShapeGeometry(new THREE.Shape([
    new THREE.Vector2(0, 0.13), new THREE.Vector2(0.12, -0.07), new THREE.Vector2(-0.12, -0.07)]));
  for (const [id, dx, dz] of [['dpad_up', 0, -1], ['dpad_right', 1, 0], ['dpad_down', 0, 1], ['dpad_left', -1, 0]]) {
    const b = part(id, dc.x + dx * 0.56, dc.z + dz * 0.56);
    b.add(armGeo, mk(0x2a2f38, 0.5, 0.08), [0, 0, 0], [0, dx ? Math.PI / 2 : 0, 0]);
    const arrow = new THREE.Mesh(arrowGeo, new THREE.MeshBasicMaterial({ color: 0xc9ced6 }));
    arrow.rotation.order = 'YXZ';
    arrow.rotation.set(-Math.PI / 2, Math.atan2(-dx, -dz), 0);
    arrow.position.set(dx * 0.1, 0.235, dz * 0.1);
    b.p.group.add(arrow);
  }

  // Sticks: dark well with a light ring, a neck, and a dished cap with a ring of grip bumps.
  const capProfile = [[0, 0.52], [0.28, 0.54], [0.5, 0.61], [0.63, 0.68], [0.7, 0.68], [0.75, 0.62], [0.76, 0.46], [0.7, 0.38], [0.5, 0.34], [0, 0.32]]
    .map(([r, h]) => new THREE.Vector2(r, h)).reverse();
  const stickGeo = new THREE.LatheGeometry(capProfile, 64);
  const neckGeo = new THREE.CylinderGeometry(0.3, 0.38, 0.4, 32);
  const bumpGeo = new THREE.SphereGeometry(0.07, 10, 8);
  const ringGeo = new THREE.TorusGeometry(0.93, 0.03, 8, 64);
  const BUMPS = 28;
  for (const [id, sx] of [['left_stick', -1.6], ['right_stick', 1.6]]) {
    const b = part(id, sx, 0.95);
    const well2 = new THREE.Mesh(new THREE.CylinderGeometry(0.92, 0.94, 0.12, 56), mk(0x0b0d11, 0.8));
    well2.position.set(sx, SURF + dome(sx, 0.95) + 0.01, 0.95);
    well2.receiveShadow = true;
    root.add(well2);
    const ring = new THREE.Mesh(ringGeo, mk(0x9aa1ad, 0.4, 0.3));
    ring.rotation.x = Math.PI / 2;
    ring.position.set(sx, SURF + dome(sx, 0.95) + 0.06, 0.95);
    root.add(ring);
    const capMat = mk(0x4a5260, 0.45, 0.05);
    capMat.side = THREE.DoubleSide; // the dished top must render from any lathe winding
    b.add(neckGeo, mk(0x15181e, 0.7), [0, 0.2, 0]);
    b.add(stickGeo, capMat);
    const bumps = new THREE.InstancedMesh(bumpGeo, capMat, BUMPS);
    const m4 = new THREE.Matrix4();
    for (let i = 0; i < BUMPS; i++) {
      const a = (i / BUMPS) * Math.PI * 2;
      m4.makeTranslation(Math.cos(a) * 0.74, 0.55, Math.sin(a) * 0.74);
      bumps.setMatrixAt(i, m4);
    }
    bumps.castShadow = true;
    b.p.group.add(bumps);
    b.halo(0.97, [0, 0.1, 0]);
  }

  // Shoulders: tubes hugging the top edge of each wing. Bumpers sit in front, triggers
  // are larger and angled back above them.
  for (const [side, sx] of [['l', -1], ['r', 1]]) {
    const mirror = (pts) => pts.map(([x, y, z]) => new THREE.Vector3(sx * x, y, z));
    const bump = part(side + '1', 0, 0, 0);
    bump.add(organicTube(mirror([[2.0, TOP + 0.0, -2.78], [3.0, TOP + 0.0, -2.82], [3.8, TOP - 0.1, -2.62], [4.25, TOP - 0.25, -2.25]]),
      () => [0.22, 0.09], { endCap: 0.08, startCap: 0.08, rings: 56, sides: 16 }), mk(0xc3c7cf, 0.5, 0.05));
    // Triggers sit behind and just below the bumpers; only their top edge and front face show.
    const trig = part(side + '2', 0, 0, 0);
    trig.add(organicTube(mirror([[1.9, TOP - 0.18, -3.4], [3.0, TOP - 0.17, -3.35], [3.85, TOP - 0.25, -3.1], [4.3, TOP - 0.42, -2.75]]),
      () => [0.36, 0.2], { endCap: 0.08, startCap: 0.08, rings: 56, sides: 20 }), mk(0xe3e5e9, 0.5, 0.03));
  }

  // Create / Options pills beside the touchpad.
  const pillGeo = slab(roundedRect(0.6, 0.22, 0.11), 0.05, 0.04, 4);
  for (const [id, sx] of [['create', -1], ['options', 1]]) {
    const b = part(id, sx * 2.4, -1.95);
    b.add(pillGeo, mk(0x4a505b, 0.45, 0.1), [0, 0, 0], [0, sx * 0.4, 0]);
    b.halo(0.4, [0, 0.14, 0]);
    b.p.halo.scale.set(1.0, 1.0, 0.55);
  }

  // Home button: plain rounded disc, no logo. A small mute-style pill sits below it (inert).
  const home = part('ps', 0, 0.3);
  home.add(new THREE.CylinderGeometry(0.3, 0.32, 0.14, 40), mk(0x0f1116, 0.4, 0.2), [0, 0.07, 0]);
  const ringMark = new THREE.Mesh(new THREE.RingGeometry(0.12, 0.16, 32), new THREE.MeshBasicMaterial({ color: 0x8793a3 }));
  ringMark.rotation.x = -Math.PI / 2;
  ringMark.position.y = 0.145;
  home.p.group.add(ringMark);
  home.halo(0.42, [0, 0.09, 0]);
  const mute = new THREE.Mesh(slab(roundedRect(0.34, 0.14, 0.07), 0.03, 0.03, 3), mk(0x2a2f38, 0.5));
  mute.position.set(0, SURF + dome(0, 0.92), 0.92);
  root.add(mute);

  // Touchpad: large, slightly convex, with a soft light strip down both sides.
  const pad = part('touchpad', 0, -1.3);
  pad.add(slab(roundedRect(3.5, 1.6, 0.3), 0.03, 0.09, 6), mk(0x9da2ad, 0.4, 0.1));
  for (const sx of [-1, 1]) {
    const strip = new THREE.Mesh(new THREE.BoxGeometry(0.05, 0.03, 1.2), new THREE.MeshBasicMaterial({ color: 0xa9d1ff }));
    strip.position.set(sx * 1.88, SURF + dome(sx * 1.88, -1.3) + 0.02, -1.3);
    root.add(strip);
  }

  // Dot anchors (root-local). Parts the leader lines leave sideways get their outer edge,
  // so the line never has to cross another control; the rest use the top centre.
  const OUTER = new Set(['l1', 'l2', 'r1', 'r2', 'dpad_left', 'circle', 'left_stick', 'right_stick']);
  const box = new THREE.Box3();
  for (const p of parts.values()) {
    box.setFromObject(p.group);
    const cx = (box.min.x + box.max.x) / 2, cz = (box.min.z + box.max.z) / 2;
    if (OUTER.has(p.id)) {
      const left = cx < 0;
      p.anchor.set(left ? box.min.x + 0.12 : box.max.x - 0.12, box.max.y - 0.05, cz);
    } else {
      p.anchor.set(cx, box.max.y, cz);
    }
  }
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
  const SVG = 'http://www.w3.org/2000/svg';
  const lines = document.createElementNS(SVG, 'svg'); // leader lines from badges to their parts
  lines.setAttribute('class', 'gp-lines');
  lines.setAttribute('aria-hidden', 'true');
  overlay.append(lines);
  container.append(overlay);

  const scene = new THREE.Scene();
  scene.environment = makeEnvironment(renderer);
  scene.environmentIntensity = 0.9;
  scene.add(new THREE.HemisphereLight(0x9fb4d6, 0x0b0e13, 0.75));
  const key = new THREE.DirectionalLight(0xfff3e2, 2.6);
  key.position.set(4, 10, 6);
  key.castShadow = true;
  key.shadow.mapSize.set(2048, 2048);
  Object.assign(key.shadow.camera, { left: -9, right: 9, top: 9, bottom: -9, near: 1, far: 32 });
  key.shadow.bias = -0.001;
  key.shadow.normalBias = 0.14;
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
    new THREE.PlaneGeometry(17, 12),
    new THREE.MeshBasicMaterial({ map: blobShadowTexture(), transparent: true, opacity: 0.8, depthWrite: false }),
  );
  blob.rotation.x = -Math.PI / 2;
  blob.position.set(0, -1.3, 0.6);
  scene.add(blob);

  const camera = new THREE.PerspectiveCamera(30, 1, 0.1, 100);
  const target = new THREE.Vector3(0, 0.2, 0.55);
  const view = { az: 0, el: 0.66, zoom: 1, tAz: 0, tEl: 0.66, tZoom: 1, fit: 18 };
  const DEFAULT = { az: 0, el: 0.66, zoom: 1 }; // ~38 degrees above the pad
  const reduceMotion = window.matchMedia('(prefers-reduced-motion: reduce)');

  let hoverId = null;
  let selectedId = null;
  let raf = 0;
  let disposed = false;
  let bound = {}; // partId -> key labels, from setBadges
  let width = 0;
  let height = 0;

  // Callout units: one per part, except the D-pad and the face buttons, which share a
  // single badge each so their leader lines never have to cross sibling controls.
  const GROUPS = [
    { id: 'dpad', title: 'D-pad', dot: 'dpad_left', parts: [['dpad_up', '↑'], ['dpad_right', '→'], ['dpad_down', '↓'], ['dpad_left', '←']] },
    { id: 'face', title: 'Buttons', dot: 'circle', parts: [['triangle', '△'], ['circle', '○'], ['cross', '✕'], ['square', '□']] },
  ];
  const grouped = new Set(GROUPS.flatMap((g) => g.parts.map(([id]) => id)));
  const ABOVE = new Set(['create', 'options', 'touchpad']); // badges in a row above the pad
  const BELOW = new Set(['ps']);                            // and below it
  const units = [];
  const addUnit = (key, partIds, dotPart, kind) => {
    const el = document.createElement('span');
    el.className = 'gp-badge';
    el.hidden = true;
    overlay.append(el);
    const poly = document.createElementNS(SVG, 'polyline');
    poly.setAttribute('class', 'gp-line');
    const dot = document.createElementNS(SVG, 'circle');
    dot.setAttribute('class', 'gp-dot');
    dot.setAttribute('r', '2.5');
    lines.append(poly, dot);
    const u = { key, partIds, dotPart, kind, el, poly, dot, w: 0, h: 0 };
    units.push(u);
    return u;
  };
  for (const g of GROUPS) addUnit('g:' + g.id, g.parts.map(([id]) => id), g.dot, 'side').group = g;
  for (const p of parts.values()) {
    if (!grouped.has(p.id)) addUnit(p.id, [p.id], p.id, ABOVE.has(p.id) ? 'above' : BELOW.has(p.id) ? 'below' : 'side');
  }

  function resize() {
    const w = container.clientWidth, h = container.clientHeight;
    if (!w || !h) return;
    width = w; height = h;
    renderer.setSize(w, h, false);
    canvas.style.width = w + 'px';
    canvas.style.height = h + 'px';
    camera.aspect = w / h;
    // Distance at which the ~11-unit-wide pad fills `fill` of the frame width (the rest holds the
    // badge columns) and its depth fits vertically.
    const tan = Math.tan(THREE.MathUtils.degToRad(camera.fov / 2));
    const fill = w >= 1200 ? 0.74 : 0.63;
    view.fit = Math.max(11 / fill / (2 * tan * camera.aspect), 8.2 / (2 * tan));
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
    view.tEl = THREE.MathUtils.clamp(view.tEl + dy * 0.005, 0.3, 1.35);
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

  /* badges: callouts in two columns beside the pad, joined to their parts by leader lines */
  const tmp = new THREE.Vector3();
  const project = (x, y, z) => {
    tmp.set(x, y, z);
    root.localToWorld(tmp);
    tmp.project(camera);
    return { x: ((tmp.x + 1) / 2) * width, y: ((1 - tmp.y) / 2) * height };
  };
  const GAP = 6;
  const MIN_WIDTH = 720; // below this the columns would not fit; the panel carries the info

  /** Spreads boxes (each {y, h}) so none overlap, staying inside [lo, hi]. */
  function spread(items, lo, hi) {
    items.sort((a, b) => a.y - b.y);
    let prev = lo - GAP;
    for (const it of items) { it.y = Math.max(it.y, prev + GAP + it.h / 2); prev = it.y + it.h / 2; }
    let limit = hi;
    for (let i = items.length - 1; i >= 0; i--) {
      const it = items[i];
      it.y = Math.min(it.y, limit - it.h / 2);
      limit = it.y - it.h / 2 - GAP;
    }
  }

  function updateBadges() {
    const show = width >= MIN_WIDTH;
    overlay.hidden = !show;
    if (!show) return;
    lines.setAttribute('width', width);
    lines.setAttribute('height', height);
    // Screen-space extents of the pad, so columns and rows sit clear of it.
    const pts = [[-5.3, 0.3, 0.8], [-4.8, -0.5, 3.8], [-4.4, 1.4, -3.4], [0, 1.4, -3.5], [0, 0.2, 2.9]];
    const xs = pts.flatMap(([x, y, z]) => [project(x, y, z).x, project(-x, y, z).x]);
    const leftEdge = Math.min(...xs), rightEdge = Math.max(...xs);
    const topY = Math.min(...pts.flatMap(([x, y, z]) => [project(x, y, z).y]));
    const bottomY = project(0, 0.2, 2.9).y;

    const live = [];
    for (const u of units) {
      const keys = u.partIds.map((id) => ({ id, keys: bound[id] || [] }));
      u.el.hidden = !keys.some((k) => k.keys.length);
      u.poly.style.display = u.dot.style.display = u.el.hidden ? 'none' : '';
      if (u.el.hidden) continue;
      if (!u.w) { u.w = u.el.offsetWidth; u.h = u.el.offsetHeight; }
      const a = parts.get(u.dotPart).anchor;
      u.pt = project(a.x, a.y, a.z);
      u.active = u.partIds.includes(hoverId) || u.partIds.includes(selectedId);
      live.push(u);
    }
    const place = (u, x, y, route) => {
      u.el.style.transform = `translate(${x}px, ${y}px)`;
      u.poly.setAttribute('points', route.map((q) => q.join(',')).join(' '));
      u.dot.setAttribute('cx', u.pt.x); u.dot.setAttribute('cy', u.pt.y);
      u.el.classList.toggle('is-active', u.active);
      for (const n of [u.poly, u.dot]) n.classList.toggle('is-active', u.active);
      if (u.group) {
        for (const row of u.el.querySelectorAll('.gp-row')) {
          row.classList.toggle('is-active', row.dataset.part === hoverId || row.dataset.part === selectedId);
        }
      }
    };

    // Side columns: horizontal from the dot to just outside the pad, a short jog, then the badge.
    for (const side of ['left', 'right']) {
      const col = live.filter((u) => u.kind === 'side' && (parts.get(u.dotPart).anchor.x < 0) === (side === 'left'));
      const items = col.map((u) => ({ u, y: u.pt.y, h: u.h }));
      spread(items, 6, height - 6);
      items.forEach(({ u, y }, i) => {
        const edge = side === 'left' ? leftEdge - 28 : rightEdge + 28;
        const x = side === 'left' ? Math.max(6, edge - u.w) : Math.min(width - 6 - u.w, edge);
        const attach = side === 'left' ? x + u.w : x;
        const elbow = side === 'left' ? leftEdge - 14 - (i % 3) * 5 : rightEdge + 14 + (i % 3) * 5;
        place(u, x, y - u.h / 2, [[u.pt.x, u.pt.y], [elbow, u.pt.y], [elbow, y], [attach, y]]);
      });
    }
    // Centre parts: badges in a row above (create / options) or below (home), straight leader lines.
    for (const u of live.filter((q) => q.kind === 'above')) {
      const x = Math.min(width - 6 - u.w, Math.max(6, u.pt.x - u.w / 2));
      const y = Math.max(6, topY - 22 - u.h);
      place(u, x, y, [[u.pt.x, u.pt.y], [u.pt.x, y + u.h]]);
    }
    for (const u of live.filter((q) => q.kind === 'below')) {
      const x = Math.min(width - 6 - u.w, Math.max(6, u.pt.x - u.w / 2));
      const y = Math.min(height - 6 - u.h, bottomY + 24);
      place(u, x, y, [[u.pt.x, u.pt.y], [u.pt.x, y]]);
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
      bound = map;
      const kbds = (keys) => [...keys.slice(0, 4).map((k) => Object.assign(document.createElement('kbd'), { textContent: k })),
        ...(keys.length > 4 ? [Object.assign(document.createElement('span'), { textContent: `+${keys.length - 4}` })] : [])];
      for (const u of units) {
        u.w = 0; // re-measure after the content changes
        if (u.group) {
          u.el.classList.add('is-group');
          u.el.replaceChildren(
            Object.assign(document.createElement('span'), { className: 'gp-title', textContent: u.group.title }),
            ...u.group.parts.filter(([id]) => (map[id] || []).length).map(([id, mark]) => {
              const row = document.createElement('span');
              row.className = 'gp-row';
              row.dataset.part = id;
              row.append(Object.assign(document.createElement('b'), { textContent: mark }), ...kbds(map[id]));
              return row;
            }));
        } else {
          u.el.replaceChildren(...kbds(map[u.partIds[0]] || []));
        }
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
