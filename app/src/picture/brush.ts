// Puts the water on a canvas, thirty times a second. The graphics card does it, for a small part of
// what filling paths costs. On a PC where it cannot be used, paths are filled after all.
import { createStrips, STRIDE } from "./strips.ts";

/** Where the picture fades in, from nothing to all of it. */
export interface Veil {
  from: number;
  to: number;
}

export interface Brush {
  /** Starts a frame. */
  begin: (width: number, height: number, veil: Veil) => void;
  /** The area between two lines over the same columns. */
  strip: (xs: number[], upper: number[], lower: number[], colour: string, alpha: number) => void;
  end: () => void;
  /** Leaves nothing on the canvas. */
  clear: () => void;
  close: () => void;
}

/** Paints on a canvas of its own, behind everything else in `box`. */
export function createBrush(box: HTMLElement): Brush {
  let brush: Brush;
  const start = () => {
    const canvas = document.createElement("canvas");
    canvas.setAttribute("aria-hidden", "true");
    box.prepend(canvas);
    // The card forgets everything when its driver starts again, as it may after sleep. The canvas
    // is then blank until somebody gives the card back, if ever, so a new one takes its place.
    const lost = () => {
      canvas.remove();
      start();
    };
    brush = onCard(canvas, lost) ?? onPaper(canvas);
  };
  start();
  return {
    begin: (width, height, veil) => brush.begin(width, height, veil),
    strip: (xs, upper, lower, colour, alpha) => brush.strip(xs, upper, lower, colour, alpha),
    end: () => brush.end(),
    clear: () => brush.clear(),
    close: () => brush.close(),
  };
}

/** Gives the canvas the pixels that the screen has for it. Returns how many go into one CSS pixel. */
export function fit(canvas: HTMLCanvasElement, width: number, height: number): number {
  const ratio = window.devicePixelRatio || 1;
  const [w, h] = [Math.round(width * ratio), Math.round(height * ratio)];
  if (canvas.width !== w || canvas.height !== h) [canvas.width, canvas.height] = [w, h];
  return ratio;
}

/** Takes away what is behind the veil, softly at both ends so that neither shows. */
export function fadeOut(c: CanvasRenderingContext2D, veil: Veil, height: number): void {
  const gradient = c.createLinearGradient(veil.from, 0, veil.to, 0);
  for (let i = 0; i <= 8; i++) {
    const u = i / 8;
    gradient.addColorStop(u, `rgb(0 0 0 / ${1 - u * u * (3 - 2 * u)})`);
  }
  c.globalAlpha = 1;
  c.globalCompositeOperation = "destination-out";
  c.fillStyle = gradient;
  c.fillRect(0, 0, veil.to, height);
  c.globalCompositeOperation = "source-over";
}

const VERTEX = `#version 300 es
layout(location = 0) in vec2 place;
layout(location = 1) in vec4 ink;
uniform vec2 size;
out vec4 tint;
out float x;
void main() {
  tint = ink;
  x = place.x;
  gl_Position = vec4(place / size * vec2(2, -2) + vec2(-1, 1), 0, 1);
}`;

const FRAGMENT = `#version 300 es
precision highp float;
in vec4 tint;
in float x;
uniform vec2 veil;
out vec4 result;
void main() {
  result = tint * smoothstep(veil.x, veil.y, x);
}`;

function onCard(canvas: HTMLCanvasElement, lost: () => void): Brush | null {
  const gl = canvas.getContext("webgl2", {
    antialias: false,
    depth: false,
    // The one that is awake anyway, on a PC with two.
    powerPreference: "low-power",
    // A processor that plays graphics card is slower than one that fills paths.
    failIfMajorPerformanceCaveat: true,
  });
  if (!gl) return null;
  canvas.addEventListener("webglcontextlost", lost);
  const program = gl.createProgram();
  for (const [type, text] of [[gl.VERTEX_SHADER, VERTEX], [gl.FRAGMENT_SHADER, FRAGMENT]] as const) {
    const shader = gl.createShader(type)!;
    gl.shaderSource(shader, text);
    gl.compileShader(shader);
    gl.attachShader(program, shader);
  }
  gl.linkProgram(program);
  gl.useProgram(program);
  const [sizeAt, veilAt] = [gl.getUniformLocation(program, "size"), gl.getUniformLocation(program, "veil")];
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(0, 2, gl.FLOAT, false, STRIDE, 0);
  gl.enableVertexAttribArray(1);
  gl.vertexAttribPointer(1, 4, gl.UNSIGNED_BYTE, true, STRIDE, 8);
  gl.enable(gl.BLEND);
  gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
  const strips = createStrips();
  let empty = true;

  return {
    begin(width, height, veil) {
      strips.start(0.5 / fit(canvas, width, height));
      gl.viewport(0, 0, canvas.width, canvas.height);
      gl.uniform2f(sizeAt, width, height);
      gl.uniform2f(veilAt, veil.from, veil.to);
    },
    strip: strips.add,
    end() {
      const data = strips.data();
      gl.clear(gl.COLOR_BUFFER_BIT);
      gl.bufferData(gl.ARRAY_BUFFER, data, gl.STREAM_DRAW);
      gl.drawArrays(gl.TRIANGLE_STRIP, 0, data.byteLength / STRIDE);
      empty = false;
    },
    clear() {
      if (!empty) gl.clear(gl.COLOR_BUFFER_BIT);
      empty = true;
    },
    close() {
      canvas.removeEventListener("webglcontextlost", lost);
      gl.getExtension("WEBGL_lose_context")?.loseContext();
    },
  };
}

function onPaper(canvas: HTMLCanvasElement): Brush {
  // Nothing is read back, but this keeps the canvas in main memory. On the graphics card, so many new
  // paths in every frame take one to three gigabytes there.
  const c = canvas.getContext("2d", { willReadFrequently: true })!;
  let frame = { veil: { from: 0, to: 1 }, height: 0 };
  // Shapes of one colour that follow each other are filled together.
  let path: Path2D | null = null;
  let filled = "";
  const fill = () => {
    if (path) c.fill(path);
    path = null;
  };
  return {
    begin(width, height, veil) {
      const ratio = fit(canvas, width, height);
      frame = { veil, height };
      c.setTransform(ratio, 0, 0, ratio, 0, 0);
      c.clearRect(0, 0, width, height);
    },
    strip(xs, upper, lower, colour, alpha) {
      const next = `${colour} ${alpha}`;
      if (path === null || next !== filled) {
        fill();
        path = new Path2D();
        filled = next;
        c.fillStyle = colour;
        c.globalAlpha = alpha;
      }
      path.moveTo(xs[0], upper[0]);
      for (let i = 1; i < xs.length; i++) path.lineTo(xs[i], upper[i]);
      for (let i = xs.length - 1; i >= 0; i--) path.lineTo(xs[i], lower[i]);
      path.closePath();
    },
    end() {
      fill();
      fadeOut(c, frame.veil, frame.height);
    },
    clear() {
      c.setTransform(1, 0, 0, 1, 0, 0);
      c.clearRect(0, 0, canvas.width, canvas.height);
    },
    close() {},
  };
}
