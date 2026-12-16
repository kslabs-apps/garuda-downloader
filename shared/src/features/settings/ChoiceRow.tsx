import { Label } from "@/components/ui/label";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";

export interface Choice {
  value: string;
  label: string;
}

interface Props {
  id: string;
  label: string;
  /** Text under the row that explains the setting. */
  hint?: string;
  value: string;
  choices: Choice[];
  onChange: (value: string) => void;
}

/** One setting with a choice of values: the label on the left, a drop-down showing the current value on the right. */
export function ChoiceRow({ id, label, hint, value, choices, onChange }: Props) {
  return (
    <div className="grid grid-cols-[minmax(0,1fr)_minmax(10rem,auto)] items-center gap-x-3 gap-y-1">
      <Label htmlFor={id} className="leading-snug [overflow-wrap:anywhere]">
        {label}
      </Label>
      <Select value={value} onValueChange={onChange}>
        <SelectTrigger id={id} className="max-w-[min(18rem,62vw)]">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          {choices.map((c) => (
            <SelectItem key={c.value} value={c.value}>
              {c.label}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
      {hint && <p className="col-span-2 text-xs text-muted-foreground [overflow-wrap:anywhere]">{hint}</p>}
    </div>
  );
}
