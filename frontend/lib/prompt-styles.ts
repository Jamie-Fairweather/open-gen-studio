/** One-click style for the prompt bar: a short name and the words it adds to the prompt. */
export type PromptStyle = {
  id: string
  label: string
  /** Added to the end of the prompt, after a comma. */
  text: string
}

/** The style chips the prompt bar offers, in the order shown. */
export const PROMPT_STYLES: readonly PromptStyle[] = [
  {
    id: "photo",
    label: "Photo",
    text: "photograph, natural light, sharp focus, fine detail",
  },
  {
    id: "cinematic",
    label: "Cinematic",
    text: "cinematic film still, dramatic lighting, shallow depth of field, film grain",
  },
  {
    id: "anime",
    label: "Anime",
    text: "anime style, clean line art, cel shading, vibrant colors",
  },
  {
    id: "illustration",
    label: "Illustration",
    text: "digital illustration, painterly, rich colors",
  },
  {
    id: "watercolor",
    label: "Watercolor",
    text: "watercolor painting, soft washes, paper texture",
  },
  {
    id: "oil",
    label: "Oil painting",
    text: "oil painting, visible brush strokes, canvas texture",
  },
  {
    id: "3d",
    label: "3D render",
    text: "3D render, soft studio lighting, smooth materials",
  },
  {
    id: "pixel",
    label: "Pixel art",
    text: "pixel art, 16-bit, limited palette",
  },
  {
    id: "line-art",
    label: "Line art",
    text: "black and white line art, ink drawing, clean lines",
  },
  {
    id: "fantasy",
    label: "Fantasy",
    text: "epic fantasy art, magical atmosphere, intricate detail",
  },
  {
    id: "minimal",
    label: "Minimal",
    text: "minimalist, flat design, simple shapes, negative space",
  },
  {
    id: "neon",
    label: "Neon",
    text: "neon lights, cyberpunk, glowing colors, night",
  },
]

/** True when `prompt` already holds the style's words (so its chip shows as on). */
export function hasStyle(prompt: string, style: PromptStyle): boolean {
  return prompt.toLowerCase().includes(style.text.toLowerCase())
}

/**
 * The prompt with the style's words added after a comma, or taken out again (with the
 * comma that joined them) when the prompt already holds them. Other words are left alone.
 */
export function toggleStyle(prompt: string, style: PromptStyle): string {
  const at = prompt.toLowerCase().indexOf(style.text.toLowerCase())
  if (at >= 0) {
    const before = prompt.slice(0, at).replace(/[\s,]+$/, "")
    const after = prompt.slice(at + style.text.length).replace(/^[\s,]+/, "")
    return before && after ? `${before}, ${after}` : before || after
  }
  const base = prompt.replace(/[\s,]+$/, "")
  return base ? `${base}, ${style.text}` : style.text
}
