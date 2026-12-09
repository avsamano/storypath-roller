"""/game, /sheet, /roster, /status, /rolls, /help."""
from __future__ import annotations

import datetime as dt
import io
import json
from importlib import resources as pkg

import discord
import yaml
from discord import app_commands
from discord.ext import commands

from ..core import UserError, context, describe_resources, pick_character, record, require_sg
from ..dice import RollResult
from ..permissions import campaign_channel, is_sg
from ..render import outcome_line
from ..sheet import ATTRIBUTES, SKILLS, SheetError, display, norm, parse, public_view
from .common import STATUS_CHOICES, character_autocomplete


def template_text() -> str:
    return pkg.files("storypath_roller").joinpath("data/character-template.yaml").read_text(encoding="utf-8")


class ConfirmImport(discord.ui.View):
    def __init__(self, user_id: int, game_channel_id: int, owner_id: int | None, sheet, text: str):
        super().__init__(timeout=600)
        self.user_id, self.game_channel_id, self.owner_id = user_id, game_channel_id, owner_id
        self.sheet, self.text = sheet, text

    async def interaction_check(self, interaction: discord.Interaction) -> bool:
        return interaction.user.id == self.user_id

    @discord.ui.button(label="Import", style=discord.ButtonStyle.success)
    async def confirm(self, interaction: discord.Interaction, button: discord.ui.Button):
        store = interaction.client.store
        char, replaced = await store.save_character(self.game_channel_id, self.owner_id, self.sheet, self.text)
        self.stop()
        verb = "Updated" if replaced else "Imported"
        await interaction.response.edit_message(content=f"{verb} {char.name}.", embed=None, view=None)
        game = await store.get_game(self.game_channel_id)
        owner = f"<@{self.owner_id}>" if self.owner_id else "the SG, as an NPC"
        note = f"📄 {interaction.user.mention} {verb.lower()} {char.name}'s sheet. {char.name} belongs to {owner}."
        try:
            await interaction.channel.send(note, allowed_mentions=discord.AllowedMentions.none())
        except discord.HTTPException:
            pass
        await record(interaction.client, game, note.removeprefix("📄 "), channel_id=interaction.channel_id, character_id=char.id)

    @discord.ui.button(label="Cancel", style=discord.ButtonStyle.secondary)
    async def cancel(self, interaction: discord.Interaction, button: discord.ui.Button):
        self.stop()
        await interaction.response.edit_message(content="Import cancelled.", embed=None, view=None)


def sheet_embed(char, include_secret: bool, res=None) -> discord.Embed:
    sheet = char.sheet
    data = public_view(sheet, include_secret)
    e = discord.Embed(title=sheet.name, description=sheet.concept or None, color=discord.Color.dark_teal())
    if sheet.image:
        e.set_thumbnail(url=sheet.image)
    a = sheet.attributes
    e.add_field(name="Mental", value=f"Intellect {a['intellect']}\nCunning {a['cunning']}\nResolve {a['resolve']}")
    e.add_field(name="Physical", value=f"Might {a['might']}\nDexterity {a['dexterity']}\nStamina {a['stamina']}")
    e.add_field(name="Social", value=f"Presence {a['presence']}\nManipulation {a['manipulation']}\nComposure {a['composure']}")
    skills = [f"{display(k)} {v}" for k, v in sheet.skills.items() if v]
    e.add_field(name="Skills", value=", ".join(skills) or "None", inline=False)
    specs = [f"{s['name']} ({display(norm(s['skill']))})" for s in data.get("specialties") or [] if s.get("name")]
    if specs:
        e.add_field(name="Specialties", value=", ".join(specs), inline=False)
    paths = [f"{p['name']} {p.get('rating', 1)}" for p in data.get("paths") or [] if p.get("name")]
    if paths:
        e.add_field(name="Paths", value=", ".join(paths), inline=False)
    edges = [f"{x['name']} {x.get('dots', '')}".strip() for x in data.get("edges") or [] if x.get("name")]
    if edges:
        e.add_field(name="Edges", value=", ".join(edges), inline=False)
    gifts = [g["name"] for g in data.get("gifts") or [] if g.get("name")]
    if gifts:
        e.add_field(name="Gifts", value=", ".join(gifts), inline=False)
    f = sheet.facets
    e.add_field(name="Facets", value=f"Destructive {f['destructive']}, Intuitive {f['intuitive']}, Reflective {f['reflective']}", inline=False)
    if res is not None:
        e.add_field(name="Current", value=describe_resources(char, res), inline=False)
    asp = [a.get("text") for a in data.get("aspirations") or [] if a.get("text")]
    if asp:
        e.add_field(name="Aspirations", value="\n".join(f"• {x}" for x in asp), inline=False)
    owner = f"<@{char.owner_id}>" if char.owner_id else "NPC"
    e.set_footer(text=f"Status: {char.status} · Target number {sheet.target}")
    e.add_field(name="Player", value=owner, inline=True)
    return e


class SetupCog(commands.Cog):
    def __init__(self, bot):
        self.bot = bot

    game = app_commands.Group(name="game", description="Set up a campaign in this channel", guild_only=True)
    sheet = app_commands.Group(name="sheet", description="Character sheets", guild_only=True)
    roster = app_commands.Group(name="roster", description="Player and character status (SG)", guild_only=True)
    status = app_commands.Group(name="status", description="Mark yourself away or back", guild_only=True)

    # /game

    @game.command(name="setup", description="Start a game in this campaign channel")
    @app_commands.describe(sg_log="Optional: a private channel that gets a copy of everything /log shows")
    async def game_setup(self, interaction: discord.Interaction, sg_log: discord.TextChannel | None = None):
        if isinstance(interaction.channel, discord.Thread):
            raise UserError("Run /game setup in the campaign channel itself, not in a thread.")
        campaign = campaign_channel(interaction.channel)
        if campaign is None:
            raise UserError("Run this in a text channel.")
        if not is_sg(interaction.user, campaign):
            raise UserError("Only this channel's SG can set up a game here. An admin makes someone SG by allowing them "
                            "Manage Threads in this channel's own permissions.")
        await self.bot.store.setup_game(campaign.id, interaction.guild.id, sg_log.id if sg_log else None)
        text = f"Game ready in {campaign.mention}. Players can now load characters with /sheet import."
        if sg_log:
            text += f" {sg_log.mention} gets a copy of the game's history."
        await interaction.response.send_message(text, ephemeral=True)
        if sg_log:
            await sg_log.send(f"This channel gets a copy of {campaign.mention}'s history.",
                              allowed_mentions=discord.AllowedMentions.none())

    @game.command(name="settings", description="Change vote timing, dice animation, or the SG log channel (SG)")
    @app_commands.describe(vote_hours="Hours before silent players count as a yes",
                           dice_animation="Show animated dice on rolls",
                           sg_log="A private channel that gets a copy of everything /log shows",
                           sg_log_off="Stop copying the history to a channel")
    async def game_settings(self, interaction: discord.Interaction, vote_hours: app_commands.Range[int, 1, 168] | None = None,
                            dice_animation: bool | None = None, sg_log: discord.TextChannel | None = None,
                            sg_log_off: bool = False):
        ctx = await context(interaction)
        require_sg(ctx)
        if vote_hours is None and dice_animation is None and sg_log is None and not sg_log_off:
            hours = ctx.game.vote_hours
            log_text = f"<#{ctx.game.sg_log_channel_id}>" if ctx.game.sg_log_channel_id else "off"
            anim = "on" if ctx.game.animate else "off"
            await interaction.response.send_message(
                f"Momentum votes wait {hours} hours. Dice animation: {anim}. SG log channel: {log_text}.", ephemeral=True)
            return
        if sg_log and sg_log_off:
            raise UserError("Pick a log channel or turn it off, not both.")
        changes = []
        if vote_hours is not None:
            await ctx.store.set_vote_hours(ctx.game.channel_id, vote_hours)
            changes.append(f"Momentum votes now wait {vote_hours} hours.")
        if dice_animation is not None:
            await ctx.store.set_animate(ctx.game.channel_id, dice_animation)
            changes.append(f"Dice animation is {'on' if dice_animation else 'off'}.")
        if sg_log:
            await ctx.store.set_sg_log(ctx.game.channel_id, sg_log.id)
            changes.append(f"{sg_log.mention} now gets a copy of the game's history.")
            await sg_log.send(f"This channel gets a copy of {ctx.campaign.mention}'s history.",
                              allowed_mentions=discord.AllowedMentions.none())
        if sg_log_off:
            await ctx.store.set_sg_log(ctx.game.channel_id, None)
            changes.append("The SG log channel is off. /log still has the history.")
        await interaction.response.send_message(" ".join(changes), ephemeral=True)

    # /sheet

    @sheet.command(name="template", description="Get the blank character template")
    async def sheet_template(self, interaction: discord.Interaction):
        file = discord.File(io.BytesIO(template_text().encode()), filename="character-template.yaml")
        await interaction.response.send_message(
            "Fill this in from your sheet, then load it with /sheet import.", file=file, ephemeral=True)

    @sheet.command(name="import", description="Load a filled-in character template")
    @app_commands.describe(file="Your filled-in template (.yaml or .txt)",
                           owner="SG only: the player this character belongs to. Leave blank for an NPC.")
    async def sheet_import(self, interaction: discord.Interaction, file: discord.Attachment, owner: discord.Member | None = None):
        ctx = await context(interaction)
        if owner is not None and not ctx.sg:
            raise UserError("Only the SG can import a character for someone else.")
        if file.size > 100_000:
            raise UserError("That file is too big for a character sheet.")
        raw = await file.read()
        try:
            text = raw.decode("utf-8-sig")
        except UnicodeDecodeError:
            raise UserError("The file needs to be plain text, like the template.")
        try:
            sheet = parse(text)
        except SheetError as err:
            listing = "\n".join(f"• {p}" for p in err.problems[:20])
            raise UserError(f"The sheet has problems to fix:\n{listing}")
        owner_id = owner.id if owner else (None if ctx.sg else ctx.user.id)
        embed = sheet_embed(type("Preview", (), {"sheet": sheet, "owner_id": owner_id, "status": "active" if owner_id else "npc"})(), True)
        note = "Check this over, then press Import."
        if sheet.warnings:
            note += "\n" + "\n".join(f"Note: {w}" for w in sheet.warnings)
        if ctx.sg and owner is None:
            note += "\nNo owner was named, so this character will be an NPC."
        await interaction.response.send_message(
            note, embed=embed, view=ConfirmImport(ctx.user.id, ctx.game.channel_id, owner_id, sheet, text), ephemeral=True)

    @sheet.command(name="view", description="Show a character sheet")
    @app_commands.describe(character="Which character", public="Show it to the channel, with secret items hidden")
    @app_commands.autocomplete(character=character_autocomplete)
    async def sheet_view(self, interaction: discord.Interaction, character: str | None = None, public: bool = False):
        ctx = await context(interaction)
        store = ctx.store
        if character:
            char = await store.find_character(ctx.game.channel_id, character)
            if char is None:
                raise UserError(f"No character called {character} here.")
        else:
            char = await pick_character(ctx, None, for_roll=False)
        mine = char.owner_id == ctx.user.id or ctx.sg
        res = await store.resources(char, ctx.session) if mine else None
        await interaction.response.send_message(
            embed=sheet_embed(char, include_secret=mine and not public, res=res if not public else None),
            ephemeral=not public)

    @sheet.command(name="edit", description="Change one Attribute or Skill, like a Tweak")
    @app_commands.describe(trait="Attribute or Skill", value="New rating")
    @app_commands.autocomplete(character=character_autocomplete)
    async def sheet_edit(self, interaction: discord.Interaction, trait: str, value: app_commands.Range[int, 0, 5], character: str | None = None):
        ctx = await context(interaction)
        char = await pick_character(ctx, character, for_roll=False)
        key = norm(trait)
        data = yaml.safe_load(char.sheet_yaml)
        section = "attributes" if key in ATTRIBUTES else "skills" if key in SKILLS else None
        if section is None:
            raise UserError(f"{trait} isn't an Attribute or Skill.")
        if section == "attributes" and value < 1:
            raise UserError("Attributes go from 1 to 5.")
        old = data.setdefault(section, {}).get(key)
        data[section][key] = value
        text = yaml.safe_dump(data, sort_keys=False, allow_unicode=True)
        try:
            parse(text)
        except SheetError as err:
            raise UserError("That change breaks the sheet: " + "; ".join(err.problems[:5]))
        await ctx.store.update_sheet_yaml(char.id, text)
        note = f"{ctx.user.mention} changed {char.name}'s {display(key)} from {old} to {value}."
        await interaction.response.send_message(f"📄 {note}", allowed_mentions=discord.AllowedMentions.none())
        await record(ctx, ctx.game, note, character_id=char.id)

    @sheet.command(name="export", description="Download a character's template file")
    @app_commands.autocomplete(character=character_autocomplete)
    async def sheet_export(self, interaction: discord.Interaction, character: str | None = None):
        ctx = await context(interaction)
        char = await pick_character(ctx, character, for_roll=False)
        name = norm(char.name) + ".yaml"
        await interaction.response.send_message(file=discord.File(io.BytesIO(char.sheet_yaml.encode()), filename=name), ephemeral=True)

    # /roster

    @roster.command(name="list", description="Every character in this game and their status")
    async def roster_list(self, interaction: discord.Interaction):
        ctx = await context(interaction)
        chars = await ctx.store.characters(ctx.game.channel_id)
        if not chars:
            raise UserError("No characters yet.")
        lines = []
        for c in chars:
            owner = f"<@{c.owner_id}>" if c.owner_id else "SG"
            extra = f", back {c.away_until}" if c.status == "away" and c.away_until else ""
            lines.append(f"**{c.name}** · {c.status}{extra} · {owner}")
        await interaction.response.send_message("\n".join(lines), ephemeral=True, allowed_mentions=discord.AllowedMentions.none())

    @roster.command(name="set", description="Change a character's status (SG)")
    @app_commands.choices(status=STATUS_CHOICES)
    @app_commands.autocomplete(character=character_autocomplete)
    async def roster_set(self, interaction: discord.Interaction, character: str, status: app_commands.Choice[str]):
        ctx = await context(interaction)
        require_sg(ctx)
        char = await pick_character(ctx, character, for_roll=False)
        if status.value != "npc" and char.owner_id is None and status.value in ("active", "away"):
            raise UserError(f"{char.name} has no player. Give them one with /roster owner first.")
        await ctx.store.set_status(char.id, status.value)
        await interaction.response.send_message(f"📋 {char.name} is now {status.value}.")
        await record(ctx, ctx.game, f"{ctx.user.mention} set {char.name} to {status.value}.", character_id=char.id)

    @roster.command(name="owner", description="Give a character to a different player, or make them an NPC (SG)")
    @app_commands.autocomplete(character=character_autocomplete)
    @app_commands.describe(player="New player. Leave blank to make the character an NPC.")
    async def roster_owner(self, interaction: discord.Interaction, character: str, player: discord.Member | None = None):
        ctx = await context(interaction)
        require_sg(ctx)
        char = await pick_character(ctx, character, for_roll=False)
        await ctx.store.set_owner(char.id, player.id if player else None)
        if player is None:
            await ctx.store.set_status(char.id, "npc")
        elif char.status == "npc":
            await ctx.store.set_status(char.id, "active")
        who = player.mention if player else "the SG as an NPC"
        await interaction.response.send_message(f"📋 {char.name} now belongs to {who}.",
                                                allowed_mentions=discord.AllowedMentions.none())
        await record(ctx, ctx.game, f"{ctx.user.mention} gave {char.name} to {who}.", character_id=char.id)

    # /status

    @status.command(name="away", description="Mark your character away. They won't vote or count toward Momentum.")
    @app_commands.describe(until="Optional return date, like 2026-12-28. The SG gets a reminder that day.")
    @app_commands.autocomplete(character=character_autocomplete)
    async def status_away(self, interaction: discord.Interaction, until: str | None = None, character: str | None = None):
        ctx = await context(interaction)
        char = await pick_character(ctx, character, for_roll=False)
        if until:
            try:
                dt.date.fromisoformat(until)
            except ValueError:
                raise UserError("Write the date as year-month-day, like 2026-12-28.")
        if char.status != "active":
            raise UserError(f"{char.name} is {char.status}, not active.")
        await ctx.store.set_status(char.id, "away", until)
        note = f"{char.name} is away" + (f" until {until}." if until else ".")
        await interaction.response.send_message(f"📋 {note}")
        await record(ctx, ctx.game, note, character_id=char.id)

    @status.command(name="back", description="Mark your character active again")
    @app_commands.autocomplete(character=character_autocomplete)
    async def status_back(self, interaction: discord.Interaction, character: str | None = None):
        ctx = await context(interaction)
        store = ctx.store
        if character:
            char = await pick_character(ctx, character, for_roll=False)
        else:
            away = [c for c in await store.owned(ctx.game.channel_id, ctx.user.id) if c.status == "away"]
            if len(away) != 1:
                raise UserError("Pick which character is back with the character option.")
            char = away[0]
        if char.status != "away":
            raise UserError(f"{char.name} isn't away.")
        await store.set_status(char.id, "active")
        await interaction.response.send_message(f"📋 {char.name} is back and active.")
        await record(ctx, ctx.game, f"{char.name} is back.", character_id=char.id)

    # /rolls

    @app_commands.command(name="rolls", description="A character's recent rolls")
    @app_commands.guild_only()
    @app_commands.autocomplete(character=character_autocomplete)
    @app_commands.describe(practice="Include practice sessions and rolls outside sessions")
    async def rolls(self, interaction: discord.Interaction, character: str | None = None, practice: bool = False):
        ctx = await context(interaction)
        store = ctx.store
        if character:
            char = await store.find_character(ctx.game.channel_id, character)
            if char is None:
                raise UserError(f"No character called {character} here.")
        else:
            char = await pick_character(ctx, None, for_roll=False)
        rows = await store.roll_history(char.id, practice)
        if not rows:
            raise UserError(f"No rolls for {char.name} yet.")
        lines = []
        for r in rows:
            payload = json.loads(r["payload"])
            result = RollResult.from_dict(payload["result"])
            status = payload.get("momentum_status")
            when = dt.datetime.fromtimestamp(r["created_at"]).strftime("%b %d")
            out = outcome_line(result.outcome(status == "passed"), result.spec.difficulty_hidden and not ctx.sg)
            tag = " [practice]" if r["practice"] else ""
            link = f"https://discord.com/channels/{interaction.guild.id}/{r['channel_id']}/{r['message_id']}" if r["message_id"] else ""
            lines.append(f"{when}{tag}: {result.spec.label}, {out} {link}".strip())
        await interaction.response.send_message("\n".join(lines)[:1900], ephemeral=True)

    # /log

    @app_commands.command(name="log", description="The game's recent history, including hidden results (SG)")
    @app_commands.guild_only()
    @app_commands.autocomplete(character=character_autocomplete)
    @app_commands.describe(character="Only show events for this character", count="How many events to show")
    async def log_command(self, interaction: discord.Interaction, character: str | None = None,
                          count: app_commands.Range[int, 1, 50] = 20):
        ctx = await context(interaction)
        require_sg(ctx)
        char_id = None
        if character:
            char = await pick_character(ctx, character, for_roll=False)
            char_id = char.id
        rows = await ctx.store.events(ctx.game.channel_id, char_id, count)
        if not rows:
            raise UserError("Nothing in the history yet.")
        lines = []
        for r in reversed(rows):
            where = f" <#{r['channel_id']}>" if r["channel_id"] and r["channel_id"] != ctx.game.channel_id else ""
            lines.append(f"<t:{int(r['created_at'])}:R>{where} {r['text']}")
        text = ""
        for line in reversed(lines):  # keep the newest when it's too long
            if len(text) + len(line) + 1 > 4000:
                break
            text = line + "\n" + text
        embed = discord.Embed(title="Game history" + (f": {char.name}" if char_id else ""), description=text.strip())
        await interaction.response.send_message(embed=embed, ephemeral=True)

    # /help

    @app_commands.command(name="help", description="How to use Storypath Roller")
    async def help(self, interaction: discord.Interaction):
        text = (
            "**Players**\n"
            "/roll opens the roll panel, or type a pool like /roll pool: Presence + Persuasion\n"
            "/sheet import loads your character. /sheet template gets the blank file.\n"
            "/momentum, /inspiration, /gift, /injury, /initiative, /rolls, /status\n\n"
            "**Storyguide**\n"
            "/game setup, /session start, /session practice, /session cast, /session reset, /session end\n"
            "/scene new, /request, /roster, /momentum add or set or reset or undo, /inspiration give or set, /log\n"
            "The 🔒 SG button on a roll shows you hidden results and lets you undo Consolation.\n\n"
            "The SG of a campaign channel is whoever has Manage Threads in that channel's own permissions."
        )
        await interaction.response.send_message(text, ephemeral=True)


async def setup(bot):
    await bot.add_cog(SetupCog(bot))
