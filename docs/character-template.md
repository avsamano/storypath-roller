# Character Template

Every character loads from one YAML file in a fixed format, whatever their sheet looks like. You copy your sheet's numbers into it by hand or with an AI's help, then upload it from `/character`.

The blank template is [`storypath_roller/data/character-template.yaml`](../storypath_roller/data/character-template.yaml), and [`examples/mara.yaml`](../examples/mara.yaml) is a filled-in example.

## Loading a Sheet

1. Run `/character` and press **Get Template**. The bot sends you the blank file, short instructions, and a prompt for having an AI fill it in. You can also download it from this repository.
2. Fill it in from your sheet.

    ![The Get Template message: steps, the wiki link, the AI prompt, and the template file](images/get-template.png)

3. Press **Import Sheet** and drop the file into the pop-up.

The bot rejects a file with a missing Attribute, an unknown Skill, or a rating out of range, and lists every problem to fix. The character belongs to whoever imports it. An SG can import a sheet for a player, or as an NPC, from `/sg` → Players.

To change a character later, open `/character` → Sheet. **Download** gives you the current file to edit, and **Replace Sheet** uploads the new version after a preview. Current Inspiration, injuries, and roll history stay.

## What the Bot Uses

- **Attributes and Skills** build every pool. All nine Attributes and all sixteen Skills need a number, even if it's 0.
- **Tier** sets the target number.
- **Stamina** builds the injury track.
- **Anything with an `enhancement` value** shows up in the roll panel's Bonuses list. That covers Edges, Gifts, gear, weapons, and Path contacts. Specialties work out their own value, and only show up on rolls of other Skills.
- **Path contacts** add their dots as Enhancement when their tag fits. A contact starts at 1 dot, and its dots come from its Path's dots, so a Path rated 1 has a 1-dot contact. Left blank, `enhancement` counts as 1. The bot warns you if a contact is worth more than its Path's rating.
- **Gifts and Skill Tricks** carry their Inspiration or Momentum cost, so using one takes the right amount. A Gift with no cost listed is free. A Skill Trick with no cost listed costs 1 Momentum, as the book says.
- **Saved roll setups** (`quick_rolls`) sit at the top of the roll panel. Their `skill` can also be a Path name. You can write them here, or save them from the roll panel with Save Roll Setup, which adds them to this file for you.
- **`secret: true`** on any item hides it from other players. Only you and the SG see it.

Everything else, such as concept, aspirations, and notes, shows on View Full Sheet but doesn't affect rolls.

## Sheets With Less Detail

A sheet only needs a name, all nine Attributes, and all sixteen Skills to load. Everything else is optional. Leave out what your sheet doesn't have, and the bot works with what's there. For example, a Path with no Skills listed still works for connection rolls, and an Edge with no `enhancement` still shows on the sheet but stays out of the Bonuses list.

## Translating With AI

Give an AI assistant your sheet and the blank template with this prompt:

```
Fill in this Storypath Roller character template from my character sheet. Keep the template's format exactly. Use only numbers and text from my sheet. Leave a field blank if my sheet doesn't say. Mark secret: true on anything my sheet marks as player knowledge or secret. List anything you weren't sure about at the end, outside the file.
```

Check its list of unsure items before you import.

## Blank Template

```yaml
character:
  name: ""
  short_name: ""      # Name shown on rolls
  tier: Talent        # Mundane, Talent, Psion, Proxy, Nova, or Aberrant
  concept: ""
  favored_approach: "" # Force, Finesse, or Resilience
  moment_of_inspiration: ""
  image: ""           # Optional portrait link

attributes:           # 1 to 5 each
  intellect: 1
  cunning: 1
  resolve: 1
  might: 1
  dexterity: 1
  stamina: 1
  presence: 1
  manipulation: 1
  composure: 1

skills:               # 0 to 5 each
  aim: 0
  athletics: 0
  close_combat: 0
  command: 0
  culture: 0
  empathy: 0
  enigmas: 0
  humanities: 0
  integrity: 0
  larceny: 0
  medicine: 0
  persuasion: 0
  pilot: 0
  science: 0
  survival: 0
  technology: 0

specialties:
  - skill: ""
    name: ""

paths:
  - name: ""
    type: origin      # origin, role, or society
    rating: 1
    skills: []        # The Path's four Skills
    community: ""
    access: ""
    contact:
      name: ""
      tag: ""
      enhancement: 1  # The contact's dots. Starts at 1
    notes: ""

edges:
  - name: ""
    dots: 1
    enhancement:      # Blank if it doesn't add to rolls
    applies_to: ""
    effect: ""

skill_tricks:
  - name: ""
    skill: ""
    momentum: 1
    effect: ""

gifts:
  - name: ""
    keyword: ""
    inspiration: 1    # 0 or blank for a Gift with no cost
    enhancement:      # Blank if it doesn't add to rolls
    applies_to: ""
    effect: ""

facets:
  destructive: { rating: 1, note: "" }
  intuitive: { rating: 1, note: "" }
  reflective: { rating: 1, note: "" }

inspiration: 3        # Maximum
defense: 1
armor: { name: "", hard: 0, soft: 0 }

gear:
  - name: ""
    enhancement:
    applies_to: ""

weapons:
  - name: ""
    enhancement: 1
    range: ""
    damage: ""
    tags: []

aspirations:
  - text: ""
    term: short       # short or long

quick_rolls:
  - name: ""
    attribute: ""
    skill: ""         # Or a Path name
    bonuses: []       # Names of specialties, Edges, Gifts, gear, weapons, or contacts
    note: ""

notes: ""
```

Any item can also take `secret: true`.
