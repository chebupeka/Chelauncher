export type LanChoice = { address: string; name: string };

export function NetworkPicker({
  choices,
  active,
  onChange,
  disabled,
  label = "Сеть",
}: {
  choices: LanChoice[];
  active: string;
  onChange: (address: string) => void;
  disabled: boolean;
  label?: string;
}) {
  return (
    <select
      className="grow"
      aria-label={label}
      value={active}
      disabled={disabled}
      onChange={(e) => onChange(e.target.value)}
    >
      {choices.map(({ name, address }) => (
        <option key={address} value={address}>
          {name ? name + " · " : ""}
          {address}
        </option>
      ))}
    </select>
  );
}
