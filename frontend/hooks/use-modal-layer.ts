import { useEffect, type RefObject } from "react"
import { openModalLayer } from "@/lib/modal-layer"

/**
 * Make the element in `ref` a real modal cover while `active`: the rest of the page is
 * inert and Tab stays inside. See `openModalLayer`.
 */
export function useModalLayer(
  ref: RefObject<HTMLElement | null>,
  active: boolean
) {
  useEffect(() => {
    const element = ref.current
    if (!active || !element) return
    return openModalLayer(element)
  }, [ref, active])
}
