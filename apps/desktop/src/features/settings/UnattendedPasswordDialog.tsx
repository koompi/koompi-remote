import { Key } from "@gravity-ui/icons";
import { Button, Description, FieldError, Form, Input, Label, Modal, TextField } from "@heroui/react";
import { useState, type FormEvent } from "react";
import { setUnattendedDialogOpen, setUnattendedPassword } from "../../app/actions";
import { useApp } from "../../app/store";
import { useT } from "../../i18n";

const MIN_LENGTH = 8;

/** Set / change the unattended-access password (the value never comes back from Rust). */
export function UnattendedPasswordDialog() {
  const isOpen = useApp((s) => s.unattendedDialogOpen);
  return (
    <Modal.Backdrop isOpen={isOpen} onOpenChange={setUnattendedDialogOpen}>
      <Modal.Container size="sm">
        <Modal.Dialog>{isOpen && <PasswordForm />}</Modal.Dialog>
      </Modal.Container>
    </Modal.Backdrop>
  );
}

function PasswordForm() {
  const t = useT();
  const [password, setPassword] = useState("");
  const [confirm, setConfirm] = useState("");
  const [submitted, setSubmitted] = useState(false);
  const [saving, setSaving] = useState(false);

  const tooShort = password.length < MIN_LENGTH;
  const mismatch = confirm !== password;

  const onSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setSubmitted(true);
    if (tooShort || mismatch) return;
    setSaving(true);
    const ok = await setUnattendedPassword(password);
    setSaving(false);
    if (ok) setUnattendedDialogOpen(false);
  };

  return (
    <Form onSubmit={onSubmit} className="contents">
      <Modal.CloseTrigger />
      <Modal.Header>
        <Modal.Icon className="bg-accent-soft text-accent-soft-foreground">
          <Key className="size-5" />
        </Modal.Icon>
        <Modal.Heading>{t.passwordDialog.title}</Modal.Heading>
        <p className="text-sm text-pretty text-muted">{t.passwordDialog.body}</p>
      </Modal.Header>
      <Modal.Body className="flex flex-col gap-4">
        <TextField
          fullWidth
          autoFocus
          type="password"
          value={password}
          onChange={setPassword}
          isInvalid={submitted && tooShort}
          validationBehavior="aria"
        >
          <Label>{t.passwordDialog.password}</Label>
          <Input autoComplete="new-password" />
          {submitted && tooShort ? (
            <FieldError>{t.passwordDialog.tooShort}</FieldError>
          ) : (
            <Description>{t.passwordDialog.tooShort}</Description>
          )}
        </TextField>
        <TextField
          fullWidth
          type="password"
          value={confirm}
          onChange={setConfirm}
          isInvalid={submitted && !tooShort && mismatch}
          validationBehavior="aria"
        >
          <Label>{t.passwordDialog.confirm}</Label>
          <Input autoComplete="new-password" />
          <FieldError>{t.passwordDialog.mismatch}</FieldError>
        </TextField>
      </Modal.Body>
      <Modal.Footer>
        <Button slot="close" variant="tertiary">
          {t.common.cancel}
        </Button>
        <Button type="submit" variant="primary" isPending={saving}>
          {t.passwordDialog.save}
        </Button>
      </Modal.Footer>
    </Form>
  );
}
