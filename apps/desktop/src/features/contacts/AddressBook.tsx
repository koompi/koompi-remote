import { ArrowRight, EllipsisVertical, Pencil, Persons, Plus, Star, StarFill, TrashBin } from "@gravity-ui/icons";
import {
  Button,
  Chip,
  Dropdown,
  EmptyState,
  Label,
  SearchField,
  Table,
  Tag,
  TagGroup,
  ToggleButton,
  Tooltip,
  type Key,
  type Selection,
} from "@heroui/react";
import { useMemo, useState } from "react";
import { connect, editContact, toggleFavourite } from "../../app/actions";
import { useApp } from "../../app/store";
import { PeerAddress } from "../../components/PeerAddress";
import { useNow } from "../../hooks/useNow";
import { useT } from "../../i18n";
import type { Contact } from "../../lib/bridge";
import { relativeTime } from "../../lib/format";
import { DeleteContactDialog } from "./DeleteContactDialog";

const ALL = "__all";
const FAVOURITES = "__favourites";

/** Saved devices: search, tag filter, favourites, edit / delete. */
export function AddressBook() {
  const t = useT();
  const contacts = useApp((s) => s.contacts);
  const now = useNow();
  const [search, setSearch] = useState("");
  const [filter, setFilter] = useState<string>(ALL);
  const [deleting, setDeleting] = useState<Contact | null>(null);

  const tags = useMemo(
    () => [...new Set(contacts.flatMap((c) => c.tags))].sort((a, b) => a.localeCompare(b)),
    [contacts],
  );
  const activeFilter = filter === ALL || filter === FAVOURITES || tags.includes(filter) ? filter : ALL;

  const rows = useMemo(() => {
    const q = search.trim().toLowerCase();
    const digits = q.replace(/\D/g, "");
    return contacts
      .filter((c) => activeFilter === ALL || (activeFilter === FAVOURITES ? c.favorite : c.tags.includes(activeFilter)))
      .filter(
        (c) =>
          !q ||
          c.alias.toLowerCase().includes(q) ||
          (digits.length > 0 && c.peerId.includes(digits)) ||
          c.tags.some((tag) => tag.toLowerCase().includes(q)),
      )
      .sort((a, b) => Number(b.favorite) - Number(a.favorite) || a.alias.localeCompare(b.alias));
  }, [contacts, search, activeFilter]);

  const onFilterChange = (keys: Selection) => {
    const [first] = keys === "all" ? [] : [...keys];
    setFilter(first === undefined ? ALL : String(first));
  };

  const onAction = (contact: Contact) => (key: Key) => {
    if (key === "connect") void connect(contact.peerId, null);
    if (key === "edit") editContact(contact.peerId);
    if (key === "delete") setDeleting(contact);
  };

  if (contacts.length === 0) {
    return (
      <EmptyState className="devices-empty">
        <Persons className="devices-empty__icon" aria-hidden="true" />
        <span className="text-base font-medium text-foreground">{t.contacts.empty}</span>
        <span className="text-sm text-muted">{t.contacts.emptyHint}</span>
        <Button size="sm" variant="ghost" className="devices-empty__action mt-2 gap-1.5 rounded-full" onPress={() => editContact()}>
          <Plus className="size-4" />
          {t.contacts.add}
        </Button>
      </EmptyState>
    );
  }

  return (
    <div className="flex flex-col gap-3">
      <div className="flex items-center gap-2">
        <SearchField value={search} onChange={setSearch} aria-label={t.contacts.search} className="flex-1">
          <SearchField.Group className="rounded-full">
            <SearchField.SearchIcon />
            <SearchField.Input placeholder={t.contacts.searchPlaceholder} />
            <SearchField.ClearButton />
          </SearchField.Group>
        </SearchField>
        {/* Add device is in the devices panel's header. */}
      </div>

      <TagGroup
        aria-label={t.contacts.filter}
        size="sm"
        selectionMode="single"
        disallowEmptySelection
        selectedKeys={new Set([activeFilter])}
        onSelectionChange={onFilterChange}
      >
        <TagGroup.List>
          <Tag id={ALL}>{t.contacts.all}</Tag>
          <Tag id={FAVOURITES} textValue={t.contacts.favourites}>
            <StarFill className="size-3" aria-hidden="true" />
            {t.contacts.favourites}
          </Tag>
          {tags.map((tag) => (
            <Tag key={tag} id={tag}>
              {tag}
            </Tag>
          ))}
        </TagGroup.List>
      </TagGroup>

      {/* Fits the 900px window without sideways scrolling: no fixed minimum
          width, and the long columns truncate or wrap. */}
      <Table variant="secondary" className="kr-table tile p-1.5">
        <Table.ScrollContainer>
          <Table.Content
            aria-label={t.home.addressBook}
            onRowAction={(key) => void connect(String(key), null)}
          >
            <Table.Header>
              <Table.Column id="favourite" className="w-10">
                <span className="sr-only">{t.contacts.favourite}</span>
              </Table.Column>
              <Table.Column id="name" isRowHeader>
                {t.contacts.colName}
              </Table.Column>
              <Table.Column id="address">{t.contacts.colAddress}</Table.Column>
              <Table.Column id="tags">{t.contacts.colTags}</Table.Column>
              <Table.Column id="last">{t.contacts.colLastSeen}</Table.Column>
              <Table.Column id="actions" className="w-24 text-end">
                <span className="sr-only">{t.contacts.colActions}</span>
              </Table.Column>
            </Table.Header>
            <Table.Body
              items={rows}
              dependencies={[now, t]}
              renderEmptyState={() => (
                <EmptyState className="py-8 text-center">{t.contacts.noMatches}</EmptyState>
              )}
            >
              {(contact) => (
                <Table.Row id={contact.peerId}>
                  <Table.Cell>
                    <ToggleButton
                      isIconOnly
                      size="sm"
                      variant="ghost"
                      isSelected={contact.favorite}
                      onChange={() => toggleFavourite(contact)}
                      aria-label={t.contacts.toggleFavourite(contact.alias)}
                    >
                      {contact.favorite ? (
                        <StarFill className="size-4 text-foreground" />
                      ) : (
                        <Star className="size-4 text-muted" />
                      )}
                    </ToggleButton>
                  </Table.Cell>
                  <Table.Cell>
                    <span className="line-clamp-2 font-medium break-words">{contact.alias || "—"}</span>
                  </Table.Cell>
                  <Table.Cell>
                    <PeerAddress id={contact.peerId} className="tracking-[0.02em] text-muted" />
                  </Table.Cell>
                  <Table.Cell>
                    <span className="flex flex-wrap gap-1">
                      {contact.tags.map((tag) => (
                        <Chip key={tag} size="sm" className="glass-flat rounded-full">
                          {tag}
                        </Chip>
                      ))}
                    </span>
                  </Table.Cell>
                  <Table.Cell>
                    <span className="text-muted">
                      {contact.lastConnectedMs ? relativeTime(contact.lastConnectedMs, now) : t.contacts.never}
                    </span>
                  </Table.Cell>
                  <Table.Cell>
                    <span className="flex items-center justify-end gap-0.5">
                      <Tooltip>
                        <Button
                          isIconOnly
                          size="sm"
                          variant="ghost"
                          aria-label={`${t.common.connect} — ${contact.alias}`}
                          onPress={() => void connect(contact.peerId, null)}
                        >
                          <ArrowRight className="size-4" />
                        </Button>
                        <Tooltip.Content>{t.common.connect}</Tooltip.Content>
                      </Tooltip>
                      <Dropdown>
                        <Button isIconOnly size="sm" variant="ghost" aria-label={t.contacts.actions(contact.alias)}>
                          <EllipsisVertical className="size-4" />
                        </Button>
                        <Dropdown.Popover placement="bottom end">
                          <Dropdown.Menu onAction={onAction(contact)}>
                            <Dropdown.Item id="connect" textValue={t.common.connect}>
                              <ArrowRight className="size-4" />
                              <Label>{t.common.connect}</Label>
                            </Dropdown.Item>
                            <Dropdown.Item id="edit" textValue={t.common.edit}>
                              <Pencil className="size-4" />
                              <Label>{t.common.edit}</Label>
                            </Dropdown.Item>
                            <Dropdown.Item id="delete" textValue={t.common.delete}>
                              <TrashBin className="size-4" />
                              <Label>{t.common.delete}</Label>
                            </Dropdown.Item>
                          </Dropdown.Menu>
                        </Dropdown.Popover>
                      </Dropdown>
                    </span>
                  </Table.Cell>
                </Table.Row>
              )}
            </Table.Body>
          </Table.Content>
        </Table.ScrollContainer>
      </Table>

      <DeleteContactDialog contact={deleting} onClose={() => setDeleting(null)} />
    </div>
  );
}
