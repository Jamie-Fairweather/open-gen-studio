import { useState } from "react"
import { describe, expect, it, vi } from "vitest"
import { render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import {
  ToolChipRow,
  ToolFieldLabel,
  ToolSurface,
  ToolSurfaceHeader,
} from "./tool-shell"

describe("tool-shell", () => {
  it("renders surface, header, label, chips", async () => {
    const user = userEvent.setup()
    const onChange = vi.fn()
    render(
      <ToolSurface className="x">
        <ToolSurfaceHeader
          title="T"
          actions={<button type="button">A</button>}
        />
        <ToolSurfaceHeader title="Bare" />
        <ToolFieldLabel>L</ToolFieldLabel>
        <ToolChipRow
          label="Mode"
          options={[
            { id: "a", label: "A" },
            { id: "b", label: "B" },
          ]}
          value="a"
          onChange={onChange}
        />
        <ToolChipRow
          label="Off"
          options={[{ id: "x", label: "X" }]}
          value="x"
          onChange={onChange}
          disabled
        />
      </ToolSurface>
    )
    expect(screen.getByText("T")).toBeTruthy()
    expect(screen.getByText("Bare")).toBeTruthy()
    await user.click(screen.getByRole("radio", { name: "B" }))
    expect(onChange).toHaveBeenCalledWith("b")
  })

  it("chips behave like radios: one Tab stop, arrow keys move the choice", async () => {
    const user = userEvent.setup()
    const onChange = vi.fn()
    function Row() {
      const [value, setValue] = useState<"a" | "b" | "c">("b")
      return (
        <>
          <button type="button">Before</button>
          <ToolChipRow
            label="Format"
            options={[
              { id: "a", label: "A" },
              { id: "b", label: "B" },
              { id: "c", label: "C" },
            ]}
            value={value}
            onChange={(v) => {
              onChange(v)
              setValue(v)
            }}
          />
          <button type="button">After</button>
        </>
      )
    }
    render(<Row />)
    expect(screen.getByRole("radiogroup", { name: "Format" })).toBeTruthy()

    // Tab enters on the chosen chip and leaves after it, not through every chip.
    screen.getByRole("button", { name: "Before" }).focus()
    await user.tab()
    expect(screen.getByRole("radio", { name: "B" })).toHaveFocus()
    await user.tab()
    expect(screen.getByRole("button", { name: "After" })).toHaveFocus()

    await user.tab({ shift: true })
    expect(screen.getByRole("radio", { name: "B" })).toHaveFocus()
    await user.keyboard("{ArrowRight}")
    expect(screen.getByRole("radio", { name: "C" })).toHaveFocus()
    expect(onChange).toHaveBeenLastCalledWith("c")
    expect(screen.getByRole("radio", { name: "C" })).toHaveAttribute(
      "aria-checked",
      "true"
    )
    await user.keyboard("{ArrowLeft}{ArrowLeft}")
    expect(screen.getByRole("radio", { name: "A" })).toHaveFocus()
    expect(onChange).toHaveBeenLastCalledWith("a")
  })
})
