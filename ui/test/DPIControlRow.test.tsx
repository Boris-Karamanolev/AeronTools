import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { DPIControlRow } from "../src/components/SettingsPrimitives";

function mount(dpi = 1600) {
  const onCommit = vi.fn();
  render(<DPIControlRow dpi={dpi} presets={[800, 1600, 3200]} min={100} max={30000} onCommit={onCommit} />);
  const field = screen.getByLabelText("Custom DPI") as HTMLInputElement;
  return { field, onCommit };
}

/** Types into the focused field, as a user who clicked into it would. */
function type(field: HTMLInputElement, text: string) {
  field.focus();
  fireEvent.change(field, { target: { value: text } });
}

// Every commit is a write to the mouse, and on the Keychron a write is a flash save.
describe("DPIControlRow's custom field", () => {
  it("writes once when Enter is pressed", () => {
    const { field, onCommit } = mount();
    type(field, "2400");
    fireEvent.keyDown(field, { key: "Enter" });

    expect(onCommit).toHaveBeenCalledExactlyOnceWith(2400);
    expect(field).not.toHaveFocus();
  });

  it("writes once when the field loses focus", () => {
    const { field, onCommit } = mount();
    type(field, "2400");
    fireEvent.blur(field);

    expect(onCommit).toHaveBeenCalledExactlyOnceWith(2400);
  });

  it("writes nothing when the field is left unchanged", () => {
    const { field, onCommit } = mount();
    field.focus();
    fireEvent.blur(field);
    field.focus();
    fireEvent.keyDown(field, { key: "Enter" });

    expect(onCommit).not.toHaveBeenCalled();
  });

  it("writes nothing when the value typed is the one the mouse has", () => {
    const { field, onCommit } = mount();
    type(field, " 1600 ");
    fireEvent.keyDown(field, { key: "Enter" });

    expect(onCommit).not.toHaveBeenCalled();
    expect(field).toHaveValue("1600");
  });

  it("writes nothing when the value clamps to the one the mouse has", () => {
    const { field, onCommit } = mount(30000);
    type(field, "99999");
    fireEvent.blur(field);

    expect(onCommit).not.toHaveBeenCalled();
    expect(field).toHaveValue("30000");
  });

  it("clamps a value out of range and writes it once", () => {
    const { field, onCommit } = mount();
    type(field, "5");
    fireEvent.keyDown(field, { key: "Enter" });

    expect(onCommit).toHaveBeenCalledExactlyOnceWith(100);
    expect(field).toHaveValue("100");
  });

  it("puts the current DPI back when the text is not a number", () => {
    const { field, onCommit } = mount();
    type(field, "fast");
    fireEvent.blur(field);

    expect(onCommit).not.toHaveBeenCalled();
    expect(field).toHaveValue("1600");
  });

  it("still writes a preset when its button is clicked", () => {
    const { onCommit } = mount();
    fireEvent.click(screen.getByRole("button", { name: "3200" }));

    expect(onCommit).toHaveBeenCalledExactlyOnceWith(3200);
  });
});
