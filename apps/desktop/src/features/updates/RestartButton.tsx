import { Button, Spinner } from "@heroui/react";
import { useState } from "react";
import { useApp } from "../../app/store";
import { installUpdate, useSessionConnected } from "../../app/updates";
import { useT } from "../../i18n";

/**
 * Restart to update, the same in the Home notice and Settings › About. While
 * a session is connected it is disabled and the text beside it (whose id is
 * `describedBy`) says to finish the session first. A spinner shows from the
 * press until the app closes.
 */
export function RestartButton({ variant, describedBy }: { variant: "primary" | "secondary"; describedBy?: string }) {
  const t = useT();
  const blocked = useSessionConnected();
  const installing = useApp((s) => s.update?.state === "installing");
  const [pressed, setPressed] = useState(false);

  const restart = async () => {
    setPressed(true);
    await installUpdate();
    setPressed(false);
  };

  return (
    <Button
      size="sm"
      // A disabled primary pill would read washed out (DESIGN.md): it waits as a secondary one.
      variant={blocked ? "secondary" : variant}
      className="rounded-full"
      isDisabled={blocked}
      isPending={installing || pressed}
      aria-describedby={describedBy}
      onPress={() => void restart()}
    >
      {({ isPending }) => (
        <>
          {isPending && <Spinner color="current" size="sm" />}
          {t.updates.restart}
        </>
      )}
    </Button>
  );
}
