import { badgeRole } from "./badge";
import type { Draft } from "./waitlist";

/** Draws the crew badge on its lanyard as a PNG. It carries the name, the role and the berth, never the email or the story. */
export async function ticketPng(draft: Draft, berth: string): Promise<Blob> {
  await document.fonts.ready;
  const canvas = document.createElement("canvas");
  canvas.width = 1200;
  canvas.height = 675;
  const g = canvas.getContext("2d")!;
  const family = getComputedStyle(document.body).fontFamily;
  const ink = "#0b1533";
  const paper = "#fff7ea";
  const card = "#fffcf5";
  const role = badgeRole(draft.role);
  const name = draft.name.trim() || "Crew";
  const fit = (text: string, size: number, width: number, weight = 900) => {
    let px = size;
    do g.font = `${weight} ${px}px ${family}`;
    while (g.measureText(text).width > width && (px -= 4) > 20);
  };
  const buoy = (x: number, y: number, r: number) => {
    for (const [rad, w, c] of [[r, r * 0.5, card], [r * 1.26, 5, ink], [r * 0.74, 5, ink]] as const) {
      g.beginPath();
      g.strokeStyle = c;
      g.lineWidth = w;
      g.arc(x, y, rad, 0, Math.PI * 2);
      g.stroke();
    }
    g.strokeStyle = "#ff5a1f";
    g.lineWidth = r * 0.48;
    for (let i = 0; i < 4; i += 1) {
      g.beginPath();
      g.arc(x, y, r, (i * Math.PI) / 2 - 0.39, (i * Math.PI) / 2 + 0.39);
      g.stroke();
    }
  };

  // The sea behind it: paper, with the role's colour on the right.
  g.fillStyle = paper;
  g.fillRect(0, 0, 1200, 675);
  g.fillStyle = role.band;
  g.fillRect(560, 0, 640, 675);
  g.fillStyle = "#8fb0ff";
  for (let y = 40; y < 675; y += 26) for (let x = 24; x < 540; x += 26) g.fillRect(x, y + Math.sin(x / 40) * 4, 3, 3);

  // The badge, hanging a little askew from its rope.
  g.save();
  g.translate(300, 0);
  g.rotate(-0.06);
  for (let i = 0; i < 13; i += 1) {
    g.fillStyle = i % 2 ? "#ff5a1f" : "#ffc93c";
    g.fillRect(-18, -20 + i * 14, 36, 14);
  }
  g.fillStyle = paper;
  g.fillRect(-8, -20, 16, 170);
  g.strokeStyle = ink;
  g.lineWidth = 4;
  g.strokeRect(-18, -20, 36, 170);
  g.beginPath();
  g.ellipse(0, 172, 15, 22, 0, 0, Math.PI * 2);
  g.lineWidth = 7;
  g.stroke();
  g.translate(-190, 196);
  g.fillStyle = ink;
  g.beginPath();
  g.roundRect(10, 12, 380, 440, 30);
  g.fill();
  g.fillStyle = card;
  g.lineWidth = 5;
  g.beginPath();
  g.roundRect(0, 0, 380, 440, 30);
  g.fill();
  g.stroke();
  g.save();
  g.beginPath();
  g.roundRect(0, 0, 380, 440, 30);
  g.clip();
  g.fillStyle = role.band;
  g.fillRect(0, 0, 380, 96);
  g.restore();
  g.beginPath();
  g.moveTo(0, 96);
  g.lineTo(380, 96);
  g.stroke();
  g.fillStyle = paper;
  g.beginPath();
  g.roundRect(150, 16, 80, 12, 6);
  g.fill();
  g.stroke();
  g.fillStyle = role.ink;
  g.font = `900 30px ${family}`;
  g.fillText("LIFELINE CREW", 28, 76);
  buoy(330, 62, 18);
  g.fillStyle = ink;
  fit(name.toUpperCase(), 64, 330);
  g.fillText(name.toUpperCase(), 28, 186);
  g.font = `600 26px ${family}`;
  g.fillStyle = "#3b4568";
  g.fillText(role.title, 28, 230);
  g.setLineDash([12, 12]);
  g.strokeStyle = ink;
  g.lineWidth = 4;
  g.beginPath();
  g.moveTo(0, 300);
  g.lineTo(380, 300);
  g.stroke();
  g.setLineDash([]);
  g.fillStyle = "#5e6684";
  g.font = `600 20px ${family}`;
  g.fillText("BERTH", 28, 346);
  g.fillStyle = "#c2410c";
  fit(berth, 64, 320, 500);
  g.fillText(berth, 28, 410);
  g.restore();

  // What it says, on the colour.
  g.fillStyle = role.ink;
  g.font = `900 72px ${family}`;
  g.fillText("ABOARD", 620, 230);
  g.fillText("LIFELINE", 620, 304);
  g.font = `600 30px ${family}`;
  g.fillText(`Berth ${berth}`, 624, 372);
  g.font = `500 26px ${family}`;
  g.fillText("Automatic margin top-up before liquidation,", 624, 446);
  g.fillText("from a vault that only pays my own address.", 624, 482);
  g.font = `700 26px ${family}`;
  g.fillText("lifeline.prashantthakur.dev", 624, 600);
  return new Promise((resolve, reject) => canvas.toBlob((blob) => (blob ? resolve(blob) : reject(new Error("no image"))), "image/png"));
}
