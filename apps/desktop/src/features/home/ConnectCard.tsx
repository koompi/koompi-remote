import { ArrowRight, Eye, EyeSlash, Key, StarFill } from "@gravity-ui/icons";
import {
  Button,
  Checkbox,
  ComboBox,
  FieldError,
  Form,
  Header,
  Input,
  InputGroup,
  Label,
  ListBox,
  Separator,
  TextField,
} from "@heroui/react";
import { useMemo, useRef, useState, type FormEvent } from "react";
import { connect } from "../../app/actions";
import { useApp } from "../../app/store";
import { OsIcon } from "../../components/OsIcon";
import { useT } from "../../i18n";
import { formatPeerId, parsePeerId } from "../../lib/bridge";
import { displayPeerId, formatAddressInput } from "../../lib/format";

interface Suggestion {
  peerId: string;
  name: string;
  os: string | null;
  favourite: boolean;
  group: "favourites" | "contacts" | "recent";
}

const MAX_PER_GROUP = 6;

/**
 * "Help someone", the second column of the connect surface: the address
 * (with autocomplete), an optional password, Connect. While offline Connect
 * stays in place, dimmed; the notice above Home says why.
 */
export function ConnectCard() {
  const t = useT();
  const contacts = useApp((s) => s.contacts);
  const recent = useApp((s) => s.recent);
  const offline = useApp((s) => s.localInfo?.status === "offline");

  const [input, setInput] = useState("");
  const [password, setPassword] = useState("");
  const [usePassword, setUsePassword] = useState(false);
  const [showPassword, setShowPassword] = useState(false);
  const [invalid, setInvalid] = useState(false);
  const [busy, setBusy] = useState(false);
  const passwordRef = useRef<HTMLInputElement>(null);

  const all = useMemo<Suggestion[]>(() => {
    const seen = new Set<string>();
    const out: Suggestion[] = [];
    for (const c of contacts) {
      seen.add(c.peerId);
      out.push({ peerId: c.peerId, name: c.alias, os: null, favourite: c.favorite, group: c.favorite ? "favourites" : "contacts" });
    }
    for (const r of recent) {
      if (seen.has(r.peerId)) continue;
      out.push({ peerId: r.peerId, name: r.peerName ?? "", os: r.os, favourite: false, group: "recent" });
    }
    return out;
  }, [contacts, recent]);

  const query = input.trim().toLowerCase();
  const digits = input.replace(/\D/g, "");
  const matches = useMemo(() => {
    if (!query) return all;
    return all.filter((s) => (digits && s.peerId.includes(digits)) || s.name.toLowerCase().includes(query));
  }, [all, query, digits]);

  const groups = (["favourites", "contacts", "recent"] as const)
    .map((group) => ({ group, items: matches.filter((m) => m.group === group).slice(0, MAX_PER_GROUP) }))
    .filter((g) => g.items.length > 0);

  const groupTitle = { favourites: t.home.favourites, contacts: t.home.fromAddressBook, recent: t.home.fromRecent };

  const onInputChange = (value: string) => {
    setInvalid(false);
    // Digits are formatted as "123 456 789" while typing; anything with
    // letters is a search over names and left alone.
    setInput(/[\p{L}]/u.test(value) ? value : formatAddressInput(value));
  };

  const resolve = (): string | null => {
    const id = parsePeerId(input);
    if (id) return id;
    // A name that matches exactly one suggestion is accepted too.
    return matches.length === 1 && query ? matches[0].peerId : null;
  };

  const onSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const peerId = resolve();
    if (!peerId) {
      setInvalid(true);
      return;
    }
    setBusy(true);
    const ok = await connect(peerId, usePassword && password ? password : null);
    setBusy(false);
    if (ok) {
      setInput("");
      setPassword("");
    }
  };

  return (
    <article aria-labelledby="help-someone-title" className="home-half flex min-w-0 flex-col">
      <h2 id="help-someone-title" className="home-title">
        {t.home.helpSomeone}
      </h2>

      <Form onSubmit={onSubmit} className="flex flex-1 flex-col" aria-labelledby="help-someone-title">
        <ComboBox
          fullWidth
          allowsCustomValue
          menuTrigger="focus"
          inputValue={input}
          onInputChange={onInputChange}
          onSelectionChange={(key) => {
            if (key != null) setInput(formatPeerId(String(key)));
          }}
          defaultFilter={() => true}
          isInvalid={invalid}
          validationBehavior="aria"
          className="gap-2 home-short:gap-1.5"
        >
          <Label className="home-half__hint text-sm font-normal text-muted">{t.home.remoteDeviceHint}</Label>
          <ComboBox.InputGroup>
            <Input
              placeholder={t.home.addressPlaceholder}
              className="home-address-input tabular h-16 rounded-2xl ps-6 text-[1.75rem] font-medium tracking-[0.02em] home-short:h-11 home-short:text-[1.375rem]"
              autoComplete="off"
              spellCheck={false}
              onKeyDown={(event) => {
                // Enter connects, as on a desktop: to the suggestion picked with the arrow keys,
                // else to what was typed. While the suggestions are open the ComboBox keeps
                // Enter for itself (it picks the suggestion and stops the form), so the form
                // is sent once that has happened. With the list closed, the form's own Enter
                // already sends it.
                if (event.key !== "Enter" || !event.isDefaultPrevented() || offline || busy) return;
                const picked = event.currentTarget.getAttribute("aria-activedescendant");
                if (!picked && !input.trim()) return;
                const form = event.currentTarget.form;
                requestAnimationFrame(() => form?.requestSubmit());
              }}
            />
            <ComboBox.Trigger className="end-3" />
          </ComboBox.InputGroup>
          <FieldError>{t.home.addressInvalid}</FieldError>
          <ComboBox.Popover>
            <ListBox aria-label={t.home.suggestions}>
              {groups.map(({ group, items }, index) => (
                <ListBox.Section key={group}>
                  {index > 0 && <Separator />}
                  <Header>{groupTitle[group]}</Header>
                  {items.map((s) => (
                    <ListBox.Item key={s.peerId} id={s.peerId} textValue={formatPeerId(s.peerId)}>
                      <span className="flex w-full min-w-0 items-center gap-2">
                        {s.favourite ? (
                          <StarFill className="size-3.5 shrink-0" aria-hidden="true" />
                        ) : (
                          <OsIcon os={s.os} className="size-3.5 shrink-0 text-muted" />
                        )}
                        <span className="min-w-0 flex-1 truncate">{s.name || displayPeerId(s.peerId)}</span>
                        {s.name && <span className="tabular shrink-0 text-xs text-muted">{displayPeerId(s.peerId)}</span>}
                      </span>
                    </ListBox.Item>
                  ))}
                </ListBox.Section>
              ))}
            </ListBox>
          </ComboBox.Popover>
        </ComboBox>

        <Checkbox
          className="mt-2 min-h-6 home-short:mt-1"
          isSelected={usePassword}
          onChange={(on) => {
            setUsePassword(on);
            setPassword("");
            if (on) requestAnimationFrame(() => passwordRef.current?.focus());
          }}
        >
          <Checkbox.Content>
            <Checkbox.Control>
              <Checkbox.Indicator />
            </Checkbox.Control>
            <Label className="text-sm">{t.home.addPassword}</Label>
          </Checkbox.Content>
        </Checkbox>

        {usePassword && (
          <TextField
            fullWidth
            name="password"
            type={showPassword ? "text" : "password"}
            value={password}
            onChange={setPassword}
            aria-label={t.home.passwordLabel}
            className="kr-rise mt-3"
          >
            <InputGroup className="h-11 rounded-2xl">
              <InputGroup.Prefix>
                <Key className="size-4 text-muted" aria-hidden="true" />
              </InputGroup.Prefix>
              <InputGroup.Input ref={passwordRef} placeholder={t.home.passwordLabel} autoComplete="off" />
              <InputGroup.Suffix className="pe-1">
                <Button
                  isIconOnly
                  size="sm"
                  variant="ghost"
                  aria-label={showPassword ? t.common.hidePassword : t.common.showPassword}
                  onPress={() => setShowPassword((v) => !v)}
                >
                  {showPassword ? <EyeSlash className="size-4" /> : <Eye className="size-4" />}
                </Button>
              </InputGroup.Suffix>
            </InputGroup>
          </TextField>
        )}

        <div className="min-h-4 flex-1 home-short:min-h-2" />
        <Button
          id="home-connect"
          type="submit"
          variant="primary"
          fullWidth
          isPending={busy}
          isDisabled={offline || busy}
          className="home-connect-button h-11 rounded-full text-base font-medium"
        >
          {t.common.connect}
          <ArrowRight className="size-4" />
        </Button>
      </Form>
    </article>
  );
}
