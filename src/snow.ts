export type SnowController = {
  setEnabled(enabled: boolean): void;
};

type Flake = {
  x: number;
  y: number;
  vx: number;
  vy: number;
  r: number;
  alpha: number;
  phase: number;
  settled: boolean;
};

type PuffParticle = {
  x: number;
  y: number;
  vx: number;
  vy: number;
  r: number;
  life: number;
};

const DRIFT_BUCKETS = 120;
const MAX_DRIFT_HEIGHT = 10;

export function setupSnowTheme(): SnowController {
  const host = document.querySelector<HTMLElement>('.conversation') || document.body;
  const canvas = document.createElement('canvas');
  canvas.id = 'snowCanvas';
  canvas.className = 'snow-canvas';
  canvas.setAttribute('aria-hidden', 'true');
  host.append(canvas);

  const mover = document.createElement('div');
  mover.className = 'snow-mover';
  mover.hidden = true;
  const buddy = document.createElement('canvas');
  buddy.id = 'snowBuddy';
  buddy.className = 'snow-buddy';
  buddy.setAttribute('aria-hidden', 'true');
  const handle = document.createElement('button');
  handle.type = 'button';
  handle.className = 'snow-buddy-handle';
  handle.title = 'Schneemann hochheben und ziehen';
  handle.setAttribute('aria-label', handle.title);
  mover.append(buddy, handle);
  document.body.append(mover);

  const BUDDY_W = 156;
  const BUDDY_H = 148;
  const bCtx = buddy.getContext('2d');
  let buddyDpr = 0;
  let mode: 'home' | 'held' | 'falling' | 'landing' | 'slush' | 'growing' = 'home';
  const breakHeight = 120;
  const rebuildFrames = 108;
  let dropHeight = 0;
  let startX = 0, startY = 0;
  const smooth = (fraction: number) => {
    const t = Math.max(0, Math.min(1, fraction));
    return t * t * (3 - 2 * t);
  };
  let pointer: number | null = null;
  let gripX = 0, gripY = 0;
  let x = 0, y = 0, fallSpeed = 0, impactX = 0, age = 0;
  let yaw = 0.25, targetYaw = 0.25;

  function floorY() { return Math.max(0, window.innerHeight - BUDDY_H); }

  function placeBuddy() {
    x = Math.max(-28, Math.min(window.innerWidth - 105, x));
    y = Math.max(-24, Math.min(floorY(), y));
    mover.style.transform = `translate3d(${x}px, ${y}px, 0)`;
    if (mover.dataset.state !== mode) {
      mover.dataset.state = mode;
      handle.tabIndex = mode === 'home' ? 0 : -1;
    }
  }

  handle.addEventListener('pointerdown', event => {
    if (!enabled || mode !== 'home' || event.button !== 0) return;
    event.preventDefault();
    pointer = event.pointerId;
    startX = x;
    startY = y;
    gripX = event.clientX - x;
    gripY = event.clientY - y;
    mode = 'held';
    handle.setPointerCapture(pointer);
    placeBuddy();
  });
  handle.addEventListener('pointermove', event => {
    if (pointer !== event.pointerId || mode !== 'held') return;
    const nextX = event.clientX - gripX;
    targetYaw = Math.max(-0.65, Math.min(0.65, (nextX - x) / 8));
    x = nextX;
    y = event.clientY - gripY;
    placeBuddy();
  });
  function dropBuddy(event: PointerEvent) {
    if (pointer !== event.pointerId || mode !== 'held') return;
    pointer = null;
    fallSpeed = 0;
    dropHeight = floorY() - y;
    if (Math.hypot(x - startX, y - startY) < 5) {
      mode = 'home';
      x = startX;
      y = startY;
    } else {
      if (event.type !== 'pointerup') dropHeight = 0;
      mode = 'falling';
    }
    placeBuddy();
  }
  handle.addEventListener('pointerup', dropBuddy);
  handle.addEventListener('pointercancel', dropBuddy);
  handle.addEventListener('lostpointercapture', dropBuddy);
  handle.addEventListener('click', event => {
    if (event.detail === 0 && mode === 'home') {
      dropHeight = 0;
      y -= 25;
      fallSpeed = -2;
      mode = 'falling';
      placeBuddy();
    }
  });

  window.addEventListener('mousemove', event => {
    if (!enabled || mode !== 'home') return;
    targetYaw = Math.max(-0.55, Math.min(0.65, (event.clientX - x - 66) / 420));
  });

  // Keep the grains fixed on each ball as it moves.
  const grains = Array.from({ length: 240 }, () => {
    const angle = Math.random() * Math.PI * 2;
    const radius = Math.sqrt(Math.random());
    return { x: Math.cos(angle) * radius, y: Math.sin(angle) * radius, size: 0.12 + Math.random() * 0.44 };
  });

  function drawSnowSphere(c: CanvasRenderingContext2D, x: number, y: number, r: number, isLight: boolean) {
    c.save();
    c.beginPath();
    c.arc(x, y, r, 0, Math.PI * 2);
    const grad = c.createRadialGradient(x - r * 0.36, y - r * 0.38, r * 0.08, x + r * 0.12, y + r * 0.15, r * 1.06);
    if (isLight) {
      grad.addColorStop(0, '#ffffff');
      grad.addColorStop(0.55, '#eaf2fc');
      grad.addColorStop(0.88, '#c6daf1');
      grad.addColorStop(1, '#a9c5e4');
    } else {
      grad.addColorStop(0, '#ffffff');
      grad.addColorStop(0.48, '#e3eefb');
      grad.addColorStop(0.84, '#b6cde7');
      grad.addColorStop(1, '#8ea9ca');
    }
    c.fillStyle = grad;
    c.fill();
    c.clip();
    for (const grain of grains) {
      c.fillStyle = grain.y > grain.x ? 'rgba(57,85,110,0.15)' : 'rgba(255,255,255,0.58)';
      c.fillRect(x + grain.x * r, y + grain.y * r, grain.size, grain.size);
    }
    c.restore();
  }

  function drawSnowMound(isLight: boolean) {
    ctx!.save();
    ctx!.translate(0, height - BUDDY_H);
    // 1. Sculpted bottom-left snow mound
    ctx!.save();
    ctx!.beginPath();
    ctx!.moveTo(0, BUDDY_H);
    ctx!.lineTo(0, BUDDY_H - 42);
    ctx!.bezierCurveTo(26, BUDDY_H - 50, 56, BUDDY_H - 44, 84, BUDDY_H - 34);
    ctx!.bezierCurveTo(114, BUDDY_H - 23, 134, BUDDY_H - 12, 152, BUDDY_H);
    ctx!.closePath();
    const moundGrad = ctx!.createLinearGradient(0, BUDDY_H - 50, 0, BUDDY_H);
    if (isLight) {
      moundGrad.addColorStop(0, '#f3f8ff');
      moundGrad.addColorStop(0.55, '#dceaff');
      moundGrad.addColorStop(1, '#bdd6f5');
    } else {
      moundGrad.addColorStop(0, '#f2f7ff');
      moundGrad.addColorStop(0.5, '#cfe0f5');
      moundGrad.addColorStop(1, '#9ab7da');
    }
    ctx!.fillStyle = moundGrad;
    ctx!.shadowColor = isLight ? 'rgba(60, 110, 180, 0.25)' : 'rgba(180, 215, 255, 0.28)';
    ctx!.shadowBlur = 10;
    ctx!.fill();

    // Foreground snow lip
    ctx!.shadowBlur = 0;
    ctx!.beginPath();
    ctx!.moveTo(0, BUDDY_H);
    ctx!.lineTo(0, BUDDY_H - 22);
    ctx!.quadraticCurveTo(44, BUDDY_H - 29, 98, BUDDY_H - 12);
    ctx!.quadraticCurveTo(124, BUDDY_H - 4, 144, BUDDY_H);
    ctx!.closePath();
    const lipGrad = ctx!.createLinearGradient(0, BUDDY_H - 28, 0, BUDDY_H);
    lipGrad.addColorStop(0, 'rgba(255, 255, 255, 0.82)');
    lipGrad.addColorStop(1, isLight ? 'rgba(198, 221, 249, 0.92)' : 'rgba(176, 204, 238, 0.88)');
    ctx!.fillStyle = lipGrad;
    ctx!.fill();
    ctx!.restore();

    ctx!.restore();
  }

  function drawSnowman3D(dt: number, now: number) {
    if (!bCtx || !enabled) return;
    const isLight = document.documentElement.dataset.theme === 'light';
    const homeX = host.getBoundingClientRect().left;
    const floor = floorY();
    const scale = Math.min(window.devicePixelRatio || 1, 2);
    if (scale !== buddyDpr) {
      buddyDpr = scale;
      buddy.width = Math.round(BUDDY_W * scale);
      buddy.height = Math.round(BUDDY_H * scale);
    }

    if (mode === 'falling') {
      fallSpeed += 0.85 * dt;
      y += fallSpeed * dt;
      if (y >= floor) {
        y = floor;
        impactX = x;
        age = 0;
        mode = dropHeight >= breakHeight ? 'slush' : 'landing';
      }
    } else if (mode === 'landing') {
      age += dt;
      const progress = smooth(age / (15 + Math.abs(impactX - homeX) / 22));
      x = impactX + (homeX - impactX) * progress;
      y = floor - Math.min(9, dropHeight * 0.1) * Math.max(0, Math.sin(Math.min(1, age / 12) * Math.PI));
      if (progress === 1) mode = 'home';
    } else if (mode === 'slush') {
      age += dt;
      const travel = Math.max(0, Math.min(1, (age - 28) / (39 + Math.abs(impactX - homeX) / 19)));
      x = impactX + (homeX - impactX) * travel * travel * (3 - 2 * travel);
      y = floor;
      if (travel === 1) { mode = 'growing'; age = 0; }
    } else if (mode === 'home' || mode === 'growing') {
      x = homeX;
      y = floor;
      if (mode === 'growing' && (age += dt) >= rebuildFrames) mode = 'home';
    }
    placeBuddy();
    drawSnowMound(isLight);

    bCtx.setTransform(buddyDpr, 0, 0, buddyDpr, 0, 0);
    bCtx.clearRect(0, 0, BUDDY_W, BUDDY_H);
    const cx = 66;
    const rebuilding = mode === 'growing';
    const base = rebuilding ? smooth(age / 42) : 1;
    const torso = rebuilding ? smooth((age - 29) / 39) : 1;
    const head = rebuilding ? smooth((age - 57) / 36) : 1;
    if (mode === 'slush' || (rebuilding && base < 1)) {
      const t = rebuilding ? 32 : age;
      const spread = 1 - smooth(t / 32);
      const gradient = bCtx.createLinearGradient(0, BUDDY_H - 18, 0, BUDDY_H);
      gradient.addColorStop(0, '#f4fbff');
      gradient.addColorStop(1, '#7898b7');
      bCtx.save();
      bCtx.globalAlpha = rebuilding ? 1 - base : 1;
      bCtx.fillStyle = gradient;
      for (let i = -5; i <= 5; i++) {
        const height = 4 + (5 - Math.abs(i)) * (1.3 + spread) + Math.cos(i * 5 + t * 0.16);
        bCtx.beginPath();
        bCtx.ellipse(cx + i * (6 + spread * 4), BUDDY_H, 13, height, 0, 0, Math.PI * 2);
        bCtx.fill();
      }
      for (let i = 0; i < 36 && t < 32; i++) {
        const offset = Math.sin(i * 7.3);
        const lift = t * (1.5 + (i % 7) * 0.67) - 0.18 * t * t;
        if (lift < 0) continue;
        bCtx.fillStyle = i % 3 ? '#d9e8f4' : '#9eb6cd';
        bCtx.beginPath();
        bCtx.arc(cx + offset * (12 + t * 1.8), BUDDY_H - 4 - lift, 0.7 + i % 4 * 0.55, 0, 2 * Math.PI);
        bCtx.fill();
      }
      bCtx.restore();
      if (!rebuilding) return;
    }
    if (rebuilding) {
      // Loose snow spirals inward as each layer packs down.
      bCtx.save();
      for (let i = 0; i < 45; i++) {
        const phase = ((age + i * 19) % 42) / 42;
        const radius = (1 - phase) * 43 + 10;
        const angle = age * 0.092 + i * 2.4;
        bCtx.globalAlpha = Math.sin(phase * Math.PI) * (1 - smooth((age - 84) / 24));
        bCtx.fillStyle = '#e3f1ff';
        bCtx.beginPath();
        bCtx.arc(cx + radius * Math.cos(angle), 140 - phase * (18 + 85 * age / rebuildFrames) + 5 * Math.sin(angle), 0.7 + i % 3 * 0.45, 0, Math.PI * 2);
        bCtx.fill();
      }
      bCtx.restore();
    }

    bCtx.save();
    const compression = mode === 'landing' ? 0.12 * Math.exp(-age / 5) * Math.cos(age * 0.54) : 0;
    bCtx.translate(cx, BUDDY_H - 7);
    bCtx.scale(1 + compression, 1 - compression);
    bCtx.translate(-cx, -(BUDDY_H - 7));
    const accent = '#8b3940';
    const baseCenterY = BUDDY_H - 7 - 23.5 * base;
    const breathe = Math.sin(now * 0.0024) * 0.8;
    const yawVelocity = (targetYaw - yaw) * 0.08;
    yaw += yawVelocity * dt;
    const cosY = Math.cos(yaw);
    const sinY = Math.sin(yaw);

    const proj = (lx: number, ly: number, lz: number, originY: number) => {
      const rx = lx * cosY + lz * sinY;
      const rz = -lx * sinY + lz * cosY;
      const persp = 240 / (240 - rz);
      return { x: cx + rx * persp, y: originY + ly * persp, z: rz, s: persp };
    };

    const torsoY = baseCenterY - 20 * base - 9 * torso + breathe * 0.3;
    const headY = torsoY - 14 * torso - 11 * head + breathe * 0.2;

    // Collect depth-sorted 3D items (arms, buttons, eyes, nose, scarf tail)
    type DrawItem = { z: number; draw: () => void };
    const backItems: DrawItem[] = [];
    const frontItems: DrawItem[] = [];

    drawSnowSphere(bCtx, cx, baseCenterY, 23.5 * base, isLight);
    if (!torso) { bCtx.restore(); return; }
    bCtx.save();
    bCtx.translate(cx, torsoY);
    bCtx.scale(torso, torso);
    bCtx.translate(-cx, -torsoY);

    // 3D Twig arms
    for (const side of [-1, 1]) {
      const sh = proj(side * 15, -2, 0, torsoY);
      const el = proj(side * 25, -5 + side * 4, 4 * side, torsoY);
      const tip = proj(side * 37, -12 + side * 7, 6 * side, torsoY);
      const twig = proj(side * 28, -14 + side * 4, 4 * side, torsoY);
      const avgZ = (sh.z + tip.z) * 0.5;
      const item: DrawItem = {
        z: avgZ,
        draw: () => {
          bCtx.save();
          bCtx.strokeStyle = '#604b41';
          bCtx.lineCap = 'round';
          bCtx.lineJoin = 'round';
          bCtx.lineWidth = 2.6 * sh.s;
          bCtx.beginPath();
          bCtx.moveTo(sh.x, sh.y);
          bCtx.lineTo(el.x, el.y);
          bCtx.lineTo(tip.x, tip.y);
          bCtx.stroke();
          bCtx.lineWidth = 1.7 * el.s;
          bCtx.beginPath();
          bCtx.moveTo(el.x, el.y);
          bCtx.lineTo(twig.x, twig.y);
          bCtx.stroke();
          bCtx.restore();
        },
      };
      (avgZ < 0 ? backItems : frontItems).push(item);
    }

    // Let the scarf trail slightly as the snowman turns.
    const tailAnchor = proj(7, 10, 9, headY);
    const tailTip = proj(13 - yawVelocity * 18, 25, 12, headY);
    const tailItem: DrawItem = {
      z: tailAnchor.z,
      draw: () => {
        bCtx.save();
        bCtx.fillStyle = accent;
        bCtx.strokeStyle = 'rgba(0,0,0,0.22)';
        bCtx.lineWidth = 0.8;
        bCtx.beginPath();
        bCtx.moveTo(tailAnchor.x - 3, tailAnchor.y);
        bCtx.quadraticCurveTo(tailTip.x - 4, tailTip.y - 5, tailTip.x - 2, tailTip.y);
        bCtx.lineTo(tailTip.x + 5, tailTip.y - 1);
        bCtx.quadraticCurveTo(tailAnchor.x + 5, tailAnchor.y + 5, tailAnchor.x + 3, tailAnchor.y);
        bCtx.closePath();
        bCtx.fill();
        bCtx.stroke();
        bCtx.restore();
      },
    };


    // Draw back items
    backItems.sort((a, b) => a.z - b.z).forEach(i => i.draw());

    bCtx.save();
    bCtx.beginPath();
    bCtx.ellipse(cx, torsoY + 14, 13, 4, 0, 0, Math.PI * 2);
    bCtx.fillStyle = 'rgba(95, 130, 175, 0.25)';
    bCtx.fill();
    bCtx.restore();

    drawSnowSphere(bCtx, cx, torsoY, 17.5, isLight);

    // 3D Coal buttons on torso
    for (const by of [-4, 2.5, 9]) {
      const rAtY = Math.sqrt(Math.max(1, 17.5 * 17.5 - by * by));
      const btn = proj(0, by, rAtY, torsoY);
      if (btn.z > 1) {
        bCtx.save();
        bCtx.beginPath();
        bCtx.arc(btn.x, btn.y, 2.1 * btn.s, 0, Math.PI * 2);
        bCtx.fillStyle = '#1b222e';
        bCtx.fill();
        bCtx.beginPath();
        bCtx.arc(btn.x - 0.6, btn.y - 0.6, 0.65 * btn.s, 0, Math.PI * 2);
        bCtx.fillStyle = 'rgba(255,255,255,0.55)';
        bCtx.fill();
        bCtx.restore();
      }
    }

    frontItems.forEach(item => item.draw());
    bCtx.restore();
    if (!head) { bCtx.restore(); return; }
    bCtx.save();
    bCtx.translate(cx, headY);
    bCtx.scale(head, head);
    bCtx.translate(-cx, -headY);
    tailItem.draw();

    // Scarf neck wrap
    bCtx.save();
    bCtx.fillStyle = accent;
    bCtx.beginPath();
    bCtx.ellipse(cx, headY + 11.5, 12.5, 4.2, 0, 0, Math.PI * 2);
    bCtx.fill();
    bCtx.strokeStyle = 'rgba(255,255,255,0.28)';
    bCtx.lineWidth = 1;
    bCtx.beginPath();
    bCtx.ellipse(cx, headY + 10.6, 11.4, 2.8, 0, Math.PI * 0.1, Math.PI * 0.9);
    bCtx.stroke();
    bCtx.restore();

    // Head
    drawSnowSphere(bCtx, cx, headY, 12.5, isLight);

    // Coal eyes and carrot
    const eyeL = proj(-4.3, -2.2, 11.3, headY);
    const eyeR = proj(4.3, -2.2, 11.3, headY);
    const noseBase = proj(0, 0.8, 12.3, headY);
    const noseTip = proj(0, 1.8, 22.8, headY);

    for (const eye of [eyeL, eyeR]) {
      if (eye.z > 0.5) {
        bCtx.save();
        bCtx.beginPath();
        bCtx.arc(eye.x, eye.y, 1.45 * eye.s, 0, Math.PI * 2);
        bCtx.fillStyle = '#181e28';
        bCtx.fill();
        bCtx.beginPath();
        bCtx.arc(eye.x - 0.5, eye.y - 0.6, 0.6 * eye.s, 0, Math.PI * 2);
        bCtx.fillStyle = 'rgba(255,255,255,0.7)';
        bCtx.fill();
        bCtx.restore();
      }
    }

    // 3D Carrot nose cone
    if (noseTip.z > -4 || noseBase.z > -2) {
      const dx = noseTip.x - noseBase.x;
      const dy = noseTip.y - noseBase.y;
      const len = Math.hypot(dx, dy) || 1;
      const nx = -dy / len;
      const ny = dx / len;
      const rBase = 2.6 * noseBase.s;
      bCtx.save();
      const noseGrad = bCtx.createLinearGradient(noseBase.x, noseBase.y, noseTip.x, noseTip.y);
      noseGrad.addColorStop(0, '#ff8a1e');
      noseGrad.addColorStop(1, '#d9480f');
      bCtx.fillStyle = noseGrad;
      bCtx.beginPath();
      bCtx.moveTo(noseBase.x + nx * rBase, noseBase.y + ny * rBase);
      bCtx.lineTo(noseTip.x, noseTip.y);
      bCtx.lineTo(noseBase.x - nx * rBase, noseBase.y - ny * rBase);
      bCtx.closePath();
      bCtx.fill();
      bCtx.beginPath();
      bCtx.arc(noseBase.x, noseBase.y, rBase, 0, Math.PI * 2);
      bCtx.fillStyle = '#f97316';
      bCtx.fill();
      bCtx.restore();
    }

    // Ribbed wool cap with a folded cuff and a dusting of snow.
    const hat = rebuilding ? smooth((age - 81) / 27) : 1;
    bCtx.save();
    bCtx.globalAlpha = hat;
    bCtx.translate(cx, headY - 7 - 16 * (1 - hat));
    bCtx.rotate(-0.15);
    const wool = bCtx.createLinearGradient(-14, 0, 14, 0);
    wool.addColorStop(0, '#324955');
    wool.addColorStop(0.35, '#597887');
    wool.addColorStop(1, '#192e39');
    bCtx.fillStyle = wool;
    bCtx.beginPath();
    bCtx.moveTo(-13, 1);
    bCtx.bezierCurveTo(-13, -20, 7, -15, 11, -11);
    bCtx.quadraticCurveTo(13, -6, 13, 1);
    bCtx.fill();
    bCtx.shadowColor = '#16304466';
    bCtx.shadowBlur = 2;
    bCtx.shadowOffsetY = 1;
    bCtx.beginPath();
    bCtx.roundRect(-14, -4, 28, 7, 2.5);
    bCtx.fill();
    bCtx.shadowColor = 'transparent';
    bCtx.strokeStyle = '#aec8d455';
    bCtx.lineWidth = 0.7;
    for (let i = -12; i <= 12; i += 2) {
      bCtx.beginPath();
      bCtx.moveTo(i, -3);
      bCtx.lineTo(i, 2);
      bCtx.stroke();
    }
    bCtx.fillStyle = '#eff8ffdd';
    bCtx.beginPath();
    bCtx.ellipse(-1, -13, 6, 1.2, -0.18, 0, Math.PI * 2);
    bCtx.fill();
    bCtx.restore();
    bCtx.restore();
    bCtx.restore();
  }

  const ctx = canvas.getContext('2d');
  if (!ctx) {
    return { setEnabled() {} };
  }

  let enabled = false;
  let rafId = 0;
  let width = 0;
  let height = 0;
  let dpr = 0;

  const flakes: Flake[] = [];
  const puffs: PuffParticle[] = [];
  const drift = new Float32Array(DRIFT_BUCKETS);

  function seedDrift() {
    for (let i = 0; i < DRIFT_BUCKETS; i++) {
      const t = i / (DRIFT_BUCKETS - 1);
      const edgeFade = Math.sin(t * Math.PI);
      const wave = 0.65 + 0.25 * Math.sin(t * 17.3) + 0.15 * Math.cos(t * 7.1);
      drift[i] = Math.max(0.8, Math.min(3.5, edgeFade * wave * 2.6));
    }
  }
  seedDrift();

  const mouse = { x: -9999, y: -9999, vx: 0, vy: 0, lastX: -9999, lastY: -9999, active: false };

  function resize() {
    const nextWidth = host.clientWidth;
    const nextHeight = host.clientHeight;
    const nextDpr = Math.min(window.devicePixelRatio || 1, 2);
    if (!nextWidth || !nextHeight || (width === nextWidth && height === nextHeight && dpr === nextDpr)) return;
    if (width && height && (width !== nextWidth || height !== nextHeight)) {
      for (const flake of flakes) {
        flake.x *= nextWidth / width;
        if (flake.y >= 0) flake.y *= nextHeight / height;
      }
      puffs.length = 0;
      mouse.active = false;
    }
    width = nextWidth;
    height = nextHeight;
    dpr = nextDpr;
    const count = Math.max(12, Math.min(280, Math.round(width * height / 8000)));
    if (flakes.length > count) flakes.length = count;
    while (flakes.length < count) flakes.push(spawnFlake(true));
    canvas.width = Math.max(1, Math.floor(width * dpr));
    canvas.height = Math.max(1, Math.floor(height * dpr));
    canvas.style.width = `${width}px`;
    canvas.style.height = `${height}px`;
    ctx!.setTransform(dpr, 0, 0, dpr, 0, 0);
  }
  resize();
  window.addEventListener('resize', resize);
  if (typeof ResizeObserver !== 'undefined' && host !== document.body) {
    new ResizeObserver(resize).observe(host);
  }

  function spawnFlake(randomY = false): Flake {
    return {
      x: Math.random() * width,
      y: randomY ? Math.random() * height : -8 - Math.random() * 40,
      vx: (Math.random() - 0.5) * 0.4,
      vy: 0.55 + Math.random() * 1.15,
      r: 0.6 + Math.random() ** 2 * 2.1,
      alpha: 0.23 + Math.random() * 0.54,
      phase: Math.random() * Math.PI * 2,
      settled: false,
    };
  }

  window.addEventListener('pointermove', (event) => {
    if (!enabled) return;
    const hostRect = host === document.body
      ? { left: 0, top: 0 }
      : host.getBoundingClientRect();
    const localX = event.clientX - hostRect.left;
    const localY = event.clientY - hostRect.top;
    if (mouse.lastX === -9999) {
      mouse.lastX = localX;
      mouse.lastY = localY;
    }
    mouse.vx = Math.max(-28, Math.min(28, localX - mouse.lastX));
    mouse.vy = Math.max(-28, Math.min(28, localY - mouse.lastY));
    mouse.x = localX;
    mouse.y = localY;
    mouse.lastX = localX;
    mouse.lastY = localY;
    mouse.active = true;

    const composerInput = document.querySelector<HTMLElement>('.composer-input');
    if (!composerInput) return;
    const rawRect = composerInput.getBoundingClientRect();
    if (rawRect.width <= 0 || rawRect.height <= 0) return;
    const rect = {
      left: rawRect.left - hostRect.left,
      right: rawRect.right - hostRect.left,
      top: rawRect.top - hostRect.top,
      width: rawRect.width,
    };

    // Interactive snow plowing / rolling on top of the prompt box
    if (
      mouse.x >= rect.left - 18 &&
      mouse.x <= rect.right + 18 &&
      mouse.y >= rect.top - 26 &&
      mouse.y <= rect.top + 24
    ) {
      const speed = Math.hypot(mouse.vx, mouse.vy);
      if (speed > 0.6) {
        const normX = (mouse.x - rect.left) / rect.width;
        const centerIdx = Math.floor(normX * (DRIFT_BUCKETS - 1));
        const radius = 8;
        const dir = mouse.vx >= 0 ? 1 : -1;
        for (let offset = -radius; offset <= radius; offset++) {
          const idx = centerIdx + offset;
          if (idx < 1 || idx >= DRIFT_BUCKETS - 1) continue;
          const falloff = 1 - Math.abs(offset) / (radius + 1);
          const taken = drift[idx] * Math.min(0.45, 0.14 + speed * 0.015) * falloff;
          if (taken <= 0.05) continue;
          drift[idx] -= taken;
          const targetIdx = Math.max(1, Math.min(DRIFT_BUCKETS - 2, idx + dir * 2));
          drift[targetIdx] = Math.min(MAX_DRIFT_HEIGHT, drift[targetIdx] + taken * 0.85);
        }
        // Kick up small rolling snow puffs
        const puffCount = Math.min(5, Math.ceil(speed * 0.22));
        for (let p = 0; p < puffCount && puffs.length < 140; p++) {
          puffs.push({
            x: mouse.x + (Math.random() - 0.5) * 14,
            y: rect.top - 2 - Math.random() * 5,
            vx: mouse.vx * (0.28 + Math.random() * 0.25) + (Math.random() - 0.5) * 1.6,
            vy: -1.1 - Math.random() * 1.8 + mouse.vy * 0.12,
            r: 1.4 + Math.random() * 2.2,
            life: 1,
          });
        }
      }
    }
  });

  function relaxDrift() {
    for (let i = 1; i < DRIFT_BUCKETS - 1; i++) {
      const avg = (drift[i - 1] + drift[i] + drift[i + 1]) / 3;
      drift[i] += (avg - drift[i]) * 0.018;
      if (drift[i] > MAX_DRIFT_HEIGHT) drift[i] = MAX_DRIFT_HEIGHT;
      if (drift[i] < 0) drift[i] = 0;
    }
    drift[0] *= 0.92;
    drift[DRIFT_BUCKETS - 1] *= 0.92;
  }

  let lastTime = performance.now();
  function frame(now: number) {
    if (!enabled) {
      rafId = 0;
      return;
    }
    const dt = Math.min(2.2, Math.max(0.4, (now - lastTime) / 16.667));
    lastTime = now;

    ctx!.clearRect(0, 0, width, height);

    const isLight = document.documentElement.dataset.theme === 'light';
    const hostRect = host === document.body
      ? { left: 0, top: 0 }
      : host.getBoundingClientRect();
    const composerInput = document.querySelector<HTMLElement>('.composer-input');
    const rawCompRect = composerInput && composerInput.offsetParent !== null ? composerInput.getBoundingClientRect() : null;
    const compRect = rawCompRect ? {
      left: rawCompRect.left - hostRect.left,
      right: rawCompRect.right - hostRect.left,
      top: rawCompRect.top - hostRect.top,
      width: rawCompRect.width,
    } : null;

    // 1. Update & draw falling flakes
    for (let i = 0; i < flakes.length; i++) {
      const f = flakes[i];
      f.phase += 0.02 * dt;
      f.x += (f.vx + Math.sin(f.phase) * 0.27 + Math.sin(now * 0.0007 + f.y * 0.004) * 0.31) * dt;
      f.y += f.vy * dt;

      if (mouse.active) {
        const dx = f.x - mouse.x;
        const dy = f.y - mouse.y;
        const dist = Math.hypot(dx, dy);
        if (dist > 0.1 && dist < 85) {
          const push = (1 - dist / 85) * 0.65;
          f.vx += (dx / dist) * push + mouse.vx * 0.035;
          f.vy += (dy / dist) * push * 0.4 + mouse.vy * 0.02;
        }
      }
      f.vx *= 0.97;
      f.vy = Math.max(0.35, Math.min(2.4, f.vy + (0.46 + f.r * 0.32 - f.vy) * 0.015));

      // Check collision with prompt box top edge
      if (compRect && f.x >= compRect.left + 8 && f.x <= compRect.right - 8) {
        const bucket = Math.max(
          0,
          Math.min(DRIFT_BUCKETS - 1, Math.floor(((f.x - compRect.left) / compRect.width) * (DRIFT_BUCKETS - 1))),
        );
        const surfaceY = compRect.top - drift[bucket] * 0.6;
        if (f.y >= surfaceY && f.y <= compRect.top + 8) {
          drift[bucket] = Math.min(MAX_DRIFT_HEIGHT, drift[bucket] + 0.85);
          if (bucket > 1) drift[bucket - 1] = Math.min(MAX_DRIFT_HEIGHT, drift[bucket - 1] + 0.45);
          if (bucket < DRIFT_BUCKETS - 2) drift[bucket + 1] = Math.min(MAX_DRIFT_HEIGHT, drift[bucket + 1] + 0.45);
          flakes[i] = spawnFlake(false);
          continue;
        }
      }

      if (f.y > height + 10 || f.x < -20 || f.x > width + 20) {
        flakes[i] = spawnFlake(false);
        continue;
      }

      ctx!.beginPath();
      ctx!.arc(f.x, f.y, f.r, 0, Math.PI * 2);
      ctx!.fillStyle = isLight ? `rgba(170, 200, 238, ${f.alpha})` : `rgba(235, 244, 255, ${f.alpha})`;
      ctx!.fill();
    }

    // 2. Update & draw interactive puff / rolling snow particles
    for (let i = puffs.length - 1; i >= 0; i--) {
      const p = puffs[i];
      p.x += p.vx * dt;
      p.y += p.vy * dt;
      p.vy += 0.11 * dt;
      p.vx *= 0.985;
      p.life -= 0.024 * dt;
      if (compRect && p.vy > 0 && p.x >= compRect.left + 6 && p.x <= compRect.right - 6 && p.y >= compRect.top - 3 && p.y <= compRect.top + 6) {
        const bucket = Math.max(0, Math.min(DRIFT_BUCKETS - 1, Math.floor(((p.x - compRect.left) / compRect.width) * (DRIFT_BUCKETS - 1))));
        drift[bucket] = Math.min(MAX_DRIFT_HEIGHT, drift[bucket] + 0.35);
        puffs.splice(i, 1);
        continue;
      }
      if (p.life <= 0 || p.y > height + 10) {
        puffs.splice(i, 1);
        continue;
      }
      ctx!.beginPath();
      ctx!.arc(p.x, p.y, p.r, 0, Math.PI * 2);
      ctx!.fillStyle = isLight ? `rgba(180, 210, 245, ${p.life * 0.85})` : `rgba(242, 248, 255, ${p.life * 0.92})`;
      ctx!.fill();
    }

    // 3. Draw accumulated snow cap on top of .composer-input
    if (compRect && compRect.width > 40) {
      for (let i = 1; i < DRIFT_BUCKETS - 1; i++) {
        const t = i / (DRIFT_BUCKETS - 1);
        const taper = 0.7 + 0.3 * Math.sin(t * Math.PI);
        const cap = MAX_DRIFT_HEIGHT * (0.72 + 0.28 * Math.sin(i * 0.45));
        drift[i] = Math.min(cap, drift[i] + 0.0045 * dt * taper);
      }
    }
    relaxDrift();
    if (compRect && compRect.width > 40) {
      const inset = 10;
      const startX = compRect.left + inset;
      const spanW = compRect.width - inset * 2;
      const baseY = compRect.top + 1.5;

      ctx!.save();
      ctx!.beginPath();
      ctx!.moveTo(startX, baseY);
      for (let i = 0; i < DRIFT_BUCKETS; i++) {
        const px = startX + (i / (DRIFT_BUCKETS - 1)) * spanW;
        const py = baseY - drift[i];
        if (i === 0) {
          ctx!.lineTo(px, py);
        } else {
          const prevX = startX + ((i - 1) / (DRIFT_BUCKETS - 1)) * spanW;
          const prevY = baseY - drift[i - 1];
          const midX = (prevX + px) * 0.5;
          const midY = (prevY + py) * 0.5;
          ctx!.quadraticCurveTo(prevX, prevY, midX, midY);
        }
      }
      ctx!.lineTo(startX + spanW, baseY);
      ctx!.closePath();

      const grad = ctx!.createLinearGradient(0, baseY - MAX_DRIFT_HEIGHT, 0, baseY + 2);
      if (isLight) {
        grad.addColorStop(0, 'rgba(218, 234, 254, 0.96)');
        grad.addColorStop(1, 'rgba(195, 219, 248, 0.88)');
      } else {
        grad.addColorStop(0, 'rgba(242, 248, 255, 0.95)');
        grad.addColorStop(1, 'rgba(210, 228, 250, 0.82)');
      }
      ctx!.fillStyle = grad;
      ctx!.shadowColor = isLight ? 'rgba(60, 110, 180, 0.2)' : 'rgba(190, 220, 255, 0.35)';
      ctx!.shadowBlur = 8;
      ctx!.fill();
      ctx!.restore();
    }

    mouse.vx *= 0.82;
    mouse.vy *= 0.82;
    drawSnowman3D(dt, now);
    rafId = requestAnimationFrame(frame);
  }

  return {
    setEnabled(next: boolean) {
      enabled = next;
      canvas.hidden = !next;
      mover.hidden = !next;
      if (!next) {
        if (pointer !== null && handle.hasPointerCapture(pointer)) handle.releasePointerCapture(pointer);
        pointer = null;
        mode = 'home';
      }
      if (next && !rafId) {
        resize();
        lastTime = performance.now();
        rafId = requestAnimationFrame(frame);
      } else if (!next && rafId) {
        cancelAnimationFrame(rafId);
        rafId = 0;
        ctx.clearRect(0, 0, width, height);
      }
    },
  };
}
