import { commands } from "@/lib/generated/bindings"
import type { PromptEntry, PromptList } from "./types"

/** Most prompts the prompt library shows in one list. */
export const PROMPT_LIBRARY_LIMIT = 100

/**
 * One list of the prompt library via `list_prompts`, newest first. `query` keeps the prompts
 * holding every word of it, in any order and any case; blank keeps them all. Generate adds to
 * the recent list on its own.
 */
export async function listPrompts(
  list: PromptList,
  query = "",
  limit: number = PROMPT_LIBRARY_LIMIT
): Promise<PromptEntry[]> {
  return commands.listPrompts(list, query, limit)
}

/** Save a prompt and its negative via `save_prompt`; resolves with the saved row. */
export async function savePrompt(
  prompt: string,
  negative = ""
): Promise<PromptEntry> {
  return commands.savePrompt(prompt, negative)
}

/** Take a prompt off the saved list via `unsave_prompt`; it stays on the recent list if used. */
export async function unsavePrompt(id: string): Promise<void> {
  await commands.unsavePrompt(id)
}

/** Take a prompt off the recent list via `forget_prompt`; it stays on the saved list if saved. */
export async function forgetPrompt(id: string): Promise<void> {
  await commands.forgetPrompt(id)
}
