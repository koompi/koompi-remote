import { AlertDialog, Button } from "@heroui/react";
import { restartAsAdmin, setAdminRestartOpen } from "../../app/actions";
import { useApp } from "../../app/store";
import { useT } from "../../i18n";

/**
 * Windows: confirm before KOOMPI Remote restarts as administrator, so others can
 * control windows that run as administrator (docs/ARCHITECTURE.md §5.8).
 */
export function AdminRestartDialog() {
  const t = useT();
  const isOpen = useApp((s) => s.adminRestartOpen);
  return (
    <AlertDialog.Backdrop isOpen={isOpen} onOpenChange={setAdminRestartOpen}>
      <AlertDialog.Container>
        <AlertDialog.Dialog className="sm:max-w-[440px]">
          <AlertDialog.Header>
            <AlertDialog.Icon status="warning" />
            <AlertDialog.Heading>{t.admin.confirmTitle}</AlertDialog.Heading>
          </AlertDialog.Header>
          <AlertDialog.Body className="flex flex-col gap-2">
            <p className="text-sm text-pretty text-muted">{t.admin.confirmBody}</p>
            <p className="text-sm text-pretty text-muted">{t.admin.confirmSteps}</p>
          </AlertDialog.Body>
          <AlertDialog.Footer>
            <Button slot="close" variant="tertiary">
              {t.common.cancel}
            </Button>
            <Button slot="close" variant="primary" onPress={() => void restartAsAdmin()}>
              {t.admin.confirm}
            </Button>
          </AlertDialog.Footer>
        </AlertDialog.Dialog>
      </AlertDialog.Container>
    </AlertDialog.Backdrop>
  );
}
