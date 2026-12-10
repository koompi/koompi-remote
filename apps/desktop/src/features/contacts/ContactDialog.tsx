import { PersonPlus, Pencil } from "@gravity-ui/icons";
import {
  Button,
  Checkbox,
  Description,
  FieldError,
  Form,
  Input,
  Label,
  Modal,
  Tag,
  TagGroup,
  TextField,
  type Key,
} from "@heroui/react";
import { useState, type FormEvent, type KeyboardEvent } from "react";
import { closeContactEditor, saveContact } from "../../app/actions";
import { useApp, type ContactEditor } from "../../app/store";
import { useT } from "../../i18n";
import { formatPeerId, parsePeerId } from "../../lib/bridge";
import { displayPeerId, formatAddressInput } from "../../lib/format";

/** Add / edit an address-book entry. Opened via `editContact()`. */
export function ContactDialog() {
  const editor = useApp((s) => s.contactEditor);

  return (
    <Modal.Backdrop isOpen={!!editor} onOpenChange={(open) => !open && closeContactEditor()}>
      <Modal.Container size="sm">
        <Modal.Dialog>
          {editor && (
            <ContactForm key={`${editor.contact.peerId}:${editor.isNew}`} editor={editor} />
          )}
        </Modal.Dialog>
      </Modal.Container>
    </Modal.Backdrop>
  );
}

function ContactForm({ editor }: { editor: ContactEditor }) {
  const t = useT();
  const contacts = useApp((s) => s.contacts);
  const { contact, isNew } = editor;
  const [alias, setAlias] = useState(contact.alias);
  const [address, setAddress] = useState(contact.peerId ? formatPeerId(contact.peerId) : "");
  const [tags, setTags] = useState<string[]>(contact.tags);
  const [tagInput, setTagInput] = useState("");
  const [favorite, setFavorite] = useState(contact.favorite);
  const [submitted, setSubmitted] = useState(false);
  const [saving, setSaving] = useState(false);

  const peerId = parsePeerId(address);
  const duplicate = isNew && peerId !== null && contacts.some((c) => c.peerId === peerId);
  const addressError = !peerId ? t.home.addressInvalid : duplicate ? t.contacts.duplicate : null;

  const addTag = () => {
    const value = tagInput.trim().replace(/,$/, "");
    if (value && !tags.some((tag) => tag.toLowerCase() === value.toLowerCase())) setTags([...tags, value]);
    setTagInput("");
  };

  const onTagKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === "Enter" || event.key === ",") {
      event.preventDefault();
      addTag();
    } else if (event.key === "Backspace" && tagInput === "" && tags.length > 0) {
      setTags(tags.slice(0, -1));
    }
  };

  const onSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setSubmitted(true);
    if (addressError || !peerId) return;
    const finalTags = tagInput.trim() ? [...tags, tagInput.trim()] : tags;
    setSaving(true);
    const ok = await saveContact({
      peerId,
      alias: alias.trim() || displayPeerId(peerId),
      tags: finalTags,
      favorite,
      lastConnectedMs: contact.lastConnectedMs,
    });
    setSaving(false);
    if (ok) closeContactEditor();
  };

  return (
    <Form onSubmit={onSubmit} className="contents">
      <Modal.CloseTrigger />
      <Modal.Header>
        <Modal.Icon className="bg-accent-soft text-accent-soft-foreground">
          {isNew ? <PersonPlus className="size-5" /> : <Pencil className="size-5" />}
        </Modal.Icon>
        <Modal.Heading>{isNew ? t.contacts.addTitle : t.contacts.editTitle}</Modal.Heading>
      </Modal.Header>

      <Modal.Body className="flex flex-col gap-4">
        <TextField fullWidth name="alias" value={alias} onChange={setAlias} autoFocus>
          <Label>{t.contacts.alias}</Label>
          <Input placeholder={t.contacts.aliasPlaceholder} />
        </TextField>

        <TextField
          fullWidth
          name="address"
          value={address}
          onChange={(value) => setAddress(formatAddressInput(value))}
          isReadOnly={!isNew}
          isRequired
          isInvalid={submitted && !!addressError}
          validationBehavior="aria"
        >
          <Label>{t.contacts.address}</Label>
          <Input placeholder={t.home.addressPlaceholder} className="tabular" inputMode="numeric" />
          <FieldError>{addressError}</FieldError>
        </TextField>

        <div className="flex flex-col gap-2">
          <TextField fullWidth name="tag" value={tagInput} onChange={setTagInput}>
            <Label>{t.contacts.tags}</Label>
            <Input placeholder={t.contacts.tagsPlaceholder} onKeyDown={onTagKeyDown} onBlur={addTag} />
            <Description>{t.contacts.tagsHint}</Description>
          </TextField>
          {tags.length > 0 && (
            <TagGroup
              aria-label={t.contacts.tags}
              size="sm"
              onRemove={(keys: Set<Key>) => setTags(tags.filter((tag) => !keys.has(tag)))}
            >
              <TagGroup.List>
                {tags.map((tag) => (
                  <Tag key={tag} id={tag}>
                    {tag}
                  </Tag>
                ))}
              </TagGroup.List>
            </TagGroup>
          )}
        </div>

        <Checkbox isSelected={favorite} onChange={setFavorite}>
          <Checkbox.Content>
            <Checkbox.Control>
              <Checkbox.Indicator />
            </Checkbox.Control>
            <Label>{t.contacts.markFavourite}</Label>
          </Checkbox.Content>
        </Checkbox>
      </Modal.Body>

      <Modal.Footer>
        <Button slot="close" variant="tertiary">
          {t.common.cancel}
        </Button>
        <Button type="submit" variant="primary" isPending={saving}>
          {t.common.save}
        </Button>
      </Modal.Footer>
    </Form>
  );
}
