// The values of the Settings drop-downs (specs/ui.md, "Settings choices"). A drop-down's value
// is always text; these functions turn the stored booleans and the speed limit into it and back.

export type OnOff = "on" | "off";

export const toOnOff = (on: boolean): OnOff => (on ? "on" : "off");

export const fromOnOff = (value: string): boolean => value === "on";

export type SpeedMode = "none" | "limit";

export const toSpeedMode = (limited: boolean): SpeedMode => (limited ? "limit" : "none");

export const fromSpeedMode = (value: string): boolean => value === "limit";
