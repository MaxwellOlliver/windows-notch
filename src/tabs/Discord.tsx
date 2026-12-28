import { HeadphoneOff, Headphones, Mic, MicOff, PhoneOff } from "lucide-react";
import { useState } from "react";
import { api, type DiscordAction, type DiscordState } from "../lib/api";
import { DiscordIcon } from "../lib/DiscordIcon";
import { useLoad, useTauriEvent } from "../lib/hooks";
import { Empty, IconButton, useNotch } from "../lib/ui";

export function Discord() {
  const { attempt, notify } = useNotch();
  const { value: discord, setValue } = useLoad(api.getDiscord, notify);
  const [busy, setBusy] = useState(false);
  useTauriEvent<DiscordState>("discord", setValue);

  const act = async (action: DiscordAction) => {
    setBusy(true);
    await attempt(api.discordAction(action));
    setBusy(false);
  };

  if (!discord) return null;
  if (discord.status === "off") {
    return <Empty icon={DiscordIcon} title="Discord is not set up">Add DISCORD_CLIENT_ID to the .env file and build again.</Empty>;
  }
  if (discord.status === "closed") {
    return <Empty icon={DiscordIcon} title="Discord is not connected">{discord.error ?? "Open the Discord app to see your call here."}</Empty>;
  }
  if (discord.status !== "ready") {
    const waiting = discord.status === "signingIn";
    return (
      <Empty icon={DiscordIcon} title={waiting ? "Accept in Discord" : "Sign in to Discord"}>
        {waiting ? "Discord is asking whether Notch may see and control your calls." : discord.error ?? "Discord will ask you to allow it."}
        {!waiting && (
          <button type="button" className="main-button" disabled={busy} onClick={() => void act({ type: "signIn" })}>Sign in</button>
        )}
      </Empty>
    );
  }

  const { call, deafened } = discord;
  // Discord also silences the microphone while deafened.
  const muted = discord.muted || deafened;
  return (
    <div className="discord">
      {call ? (
        <>
          <h1>{call.name}</h1>
          <ul className="callers">
            {call.users.map((user) => (
              <li key={user.id} className={user.speaking ? "speaking" : undefined}>
                <span className="avatar">
                  <img src={user.avatar} alt="" draggable={false} />
                  {(user.muted || user.deafened) && (
                    <span className="badge" title={user.deafened ? "Deafened" : "Muted"}>
                      {user.deafened ? <HeadphoneOff size={12} /> : <MicOff size={12} />}
                    </span>
                  )}
                </span>
                <span className="caller-name">{user.name}</span>
              </li>
            ))}
          </ul>
        </>
      ) : (
        <Empty icon={DiscordIcon} title="Not in a call">Join a voice channel to see who is there.</Empty>
      )}
      <div className="call-controls">
        <IconButton
          icon={muted ? MicOff : Mic} label={muted ? "Unmute" : "Mute"} size={20} disabled={busy} className={muted ? "silenced" : ""}
          onClick={() => void act({ type: "voice", muted: !muted, ...(deafened && { deafened: false }) })}
        />
        <IconButton
          icon={deafened ? HeadphoneOff : Headphones} label={deafened ? "Undeafen" : "Deafen"} size={20} disabled={busy} className={deafened ? "silenced" : ""}
          onClick={() => void act({ type: "voice", deafened: !deafened })}
        />
        {call && <IconButton icon={PhoneOff} label="Leave call" size={20} disabled={busy} className="leave" onClick={() => void act({ type: "leave" })} />}
      </div>
    </div>
  );
}
