import { AlertDialog, Button } from "@heroui/react";
import { useState } from "react";
import { deleteContact } from "../../app/actions";
import { useT } from "../../i18n";
import type { Contact } from "../../lib/bridge";
import { displayPeerId } from "../../lib/format";

/** Confirmation before removing a device from the address book. */
export function DeleteContactDialog({ contact, onClose }: { contact: Contact | null; onClose: () => void }) {
  const t = useT();
  // Keep the last contact while the dialog animates out.
  const [last, setLast] = useState<Contact | null>(contact);
  if (contact && contact !== last) setLast(contact);
  const shown = contact ?? last;
  const name = shown ? shown.alias || displayPeerId(shown.peerId) : "";

  return (
    <AlertDialog.Backdrop isOpen={!!contact} onOpenChange={(open) => !open && onClose()}>
      <AlertDialog.Container>
        <AlertDialog.Dialog className="sm:max-w-[400px]">
          <AlertDialog.Header>
            {/* Routine housekeeping: neutral, no alarm colour. */}
            <AlertDialog.Icon status="default" />
            <AlertDialog.Heading>{t.contacts.deleteConfirmTitle}</AlertDialog.Heading>
          </AlertDialog.Header>
          <AlertDialog.Body>
            <p className="text-sm text-muted">{t.contacts.deleteConfirmBody(name)}</p>
          </AlertDialog.Body>
          <AlertDialog.Footer>
            <Button slot="close" variant="tertiary">
              {t.common.cancel}
            </Button>
            <Button
              slot="close"
              variant="primary"
              onPress={() => {
                if (shown) void deleteContact(shown.peerId);
              }}
            >
              {t.common.delete}
            </Button>
          </AlertDialog.Footer>
        </AlertDialog.Dialog>
      </AlertDialog.Container>
    </AlertDialog.Backdrop>
  );
}
