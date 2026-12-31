<div align="center">

![ViceCrew: the player and four crew members on an Ocean Beach sidewalk at sunset](docs/images/cover.jpg)

![version 0.2.0](https://img.shields.io/badge/version-0.2.0-f9489e?style=for-the-badge)
![GTA VI 1.0.2.1](https://img.shields.io/badge/GTA_VI-1.0.2.1-5b1a73?style=for-the-badge)
![VISE 1.1.0](https://img.shields.io/badge/VISE-1.1.0-5b1a73?style=for-the-badge)
![English and Portuguese](https://img.shields.io/badge/languages-EN_|_PT--BR-5b1a73?style=for-the-badge)
![MIT license](https://img.shields.io/badge/license-MIT-32194c?style=for-the-badge)

**[Download](https://github.com/pdkomito/vicecrew-gta6/releases/latest)** · [Install](#install) · [How to play](#how-to-play) · [Troubleshooting](#not-working) · [Contribute](#contribute)

</div>

Start a gang in story mode. Hire people on the street, take over the hideouts that are already on the map, run the business from an app on the in-game phone, and bring your crew along when you rob a store or go to war.

## What it does

- **Your gang**, with a name and one of eight colors that the app and the map follow.
- **40 territories**: the gang hideouts of the game. 13 are for sale; the others belong to eight rival gangs and are taken by force.
- **A crew of up to 20**, hired face to face. Four can walk, drive, fight and rob with you, and they talk to you and to each other.
- **Work that goes on without you**: they gather material, make product, sell it and stand guard.
- **A headquarters** you furnish: a safe for the cash, a locker for the guns, shelves for the product, a key rack for the vehicles. What the gang owns is what you see. Guards, and doors that open with your code.
- **War and deals**: rivals warn before they attack. Gifts turn them into partners, and partners stop attacking and pay better.
- **The gang's group chat**, in the Messages of the phone. It takes orders.
- **Everything lives in your save.** Load an older save and the gang goes back with it.

It works with the keyboard, using the keys you set in the game, and with a controller, Xbox or PlayStation. The buttons on screen follow the one in your hands.

![Three screens of the ViceCrew app](docs/images/01-phone-app.jpg)

## Requirements

1. GTA VI 1.0.2.1, from your own copy of the game, which is not included.
2. [VISE](https://github.com/letilav0/VISE/releases) 1.1.0 installed.

Offline story mode only. The mod never goes online.

## Install

1. **Close the game** and back up your save folder.
2. Download `ViceCrew-0.2.0.zip` from [Releases](https://github.com/pdkomito/vicecrew-gta6/releases/latest).
3. Open your VISE folder, the one with `vise_core.dll`.
4. Extract the ZIP there and let it merge the `plugins` folder. You should have `plugins/vicecrew.asi`.
5. Start the game and load a save.

**Did it work?** `vise.log`, in the same folder, has the line `vicecrew: version 0.2.0 loaded`, and the app with the crown is on the phone.

## How to play

1. **Start the gang.** Open **ViceCrew** on the phone, choose a name and a color.
2. **Choose the headquarters.** In **Headquarters → Choose the place**, buy one of the 13 for sale. Go there and open **Headquarters → Furniture → Place what is missing**: each piece comes against a free wall, one after the other. Accept it there, or move it with the arrows. When a room is full, go on in another one. Then tell the guards where to stand.
3. **Hire.** On the street, **Crew → Find people**. Three show up on the map. Look at one, hold the button you aim with, and pick **Recruit**.
4. **Arm them.** Most arrive with nothing. Buy in **Shop → Weapons and gear**, then **Talk → Weapon**.
5. **Give them a job.** **Talk → Job**. They work as the hours of the game go by, and get paid once a day.

![The New gang screen and the eight colors](docs/images/02-name-and-color.jpg)

### The jobs

| Job | What they do | On the map |
| --- | --- | --- |
| **Gathers material** | Fills the drums with material | Orange |
| **Makes product** | Turns material into product at a workbench | Purple |
| **Sells** | Sells the product and brings the money | Green |
| **Guards** | Defends the headquarters and the territories | Blue |

A van gathers 20% more and a motorcycle sells 10% more. People get better with time, up to level 5. Without pay they lose loyalty, and then they leave.

### With you on the street

![The player and four crew members on an Ocean Beach sidewalk](docs/images/07-crew-on-foot.jpg)

- They run to where you are, get in your vehicle and get out when you do.
- Four people and a car with three seats: whoever is left takes a car parked nearby and drives behind you.
- Each one goes around to their own door.
- When the police come for you, they answer.
- They pick up the money that falls in a robbery, and they say so in the group chat.
- If someone goes down, the others tell you. They come back after a while.
- The group chat takes orders for the whole crew: come with me, back to work, everyone sells.

![A crew member aiming a rifle across the street at night, next to Vice Beach police cars](docs/images/12-police.jpg)

![The group chat of the gang on the in-game phone, with a report and the orders to send](docs/images/14-group-messages.jpg)

### The headquarters

![A crew member at the workbench and another at the product shelf, with the safe between them](docs/images/15-headquarters-furniture.jpg)

| Furniture | What it is for |
| --- | --- |
| **Key rack** | A key for each car and motorcycle of the gang. Pick one and the route goes to it. |
| **Safe** | The cash. Put money in and take it out. |
| **Gun locker** | The weapons for the crew. |
| **Vest locker** | Vests for the crew and medkits, for them and for you. |
| **Product shelf** | What is ready to be sold. You can buy up to four. |
| **Material drums** | What the workbenches use. |
| **Workbench** | Where the product is made. You can buy a second one. |

They fill up and empty as the gang works. The key rack and the vest locker need a wall behind them.

### The product

| Product | On the street | Material | Territories you need |
| --- | --- | --- | --- |
| Weed | $40 | 1 | none |
| Pills | $70 | 1 | 2 |
| Coke | $120 | 2 | 4 |

### Territories

![Six of the 40 places](docs/images/05-hideouts.jpg)

- Each one gives $2,400 per day and makes room for two more people.
- The ones for sale cost from $60,000 to $350,000.
- To take one from a gang, go inside its territory with your crew and choose **Attack**.
- On the map, your places have a crown on the game's own icon. The card shows who runs it, the security level, the work done there and what is inside.

![The game map with the card of a place held by the gang](docs/images/09-territory-map.jpg)

### Rivals and partners

![A crew member firing at a rival at the Kamar Devon Community Center](docs/images/10-turf-war.jpg)

Kingfishers, Kolt & Associates, M7, La Polilla Negra, Final Chapter, San4San, PTT Youngin$ and Guardia Brothers have their own enemies. Hurting one pleases the others.

![The page of Kolt & Associates in the app, with the relation, a gift and a partnership](docs/images/13-partnership.jpg)

- **A gift** costs $5,000 and improves the relation, once a day.
- **A partnership** costs $15,000. They stop attacking, and the street pays you 10% more.
- **In a fight** most of them hold their ground and fire from cover, one or two go around, and some run away.
- **An attack** comes with two hours of warning, in game time. Lose the headquarters' fight and they take product, material and cash.

### Robberies

![The player at the counter of a store while the crew holds the room and the door](docs/images/11-robbery.jpg)

Bring at least two armed people into a store, a bank or a jewelry shop, and rob it as you always do. One keeps the people under control without shooting, one watches the door, and the others spread out. They answer if someone aims at you or shoots, and fire from the car on the way out. If you give yourself up, they stop. They stay out of story missions.

### Doors with a code

![The keypad next to an open door of the headquarters](docs/images/16-door-keypad.jpg)

At every place of the gang, the doors and garages to the street come locked, with a keypad on each side. You choose the four digits the first time you go in. The doors between rooms stay open.

- **Open** lets you, the crew and the car through. From outside it asks for the code.
- **Keep open** lets anyone through. **Keep closed** locks it again.
- **Remove the keypad** gives the door back to the game. Only the character who put one there by hand can take it off.
- Three wrong codes in a row give you a shock.

The lights stay on until you use a switch on the wall, or **Lights** in the app.

## Good to know

- The headquarters is always one of the 40 places. Houses and apartments do not count.
- A place of the gang is only of the gang: the people and the things the game had there leave. The game's shops, the pool tables and the arcade machines stay, and so does what would leave an invisible wall behind. During story missions, or if you lose or abandon the place, they are back.
- The furniture and the vehicles have to be inside the territory.
- The gang keeps six vehicles at most.
- **Controller:** tested with simulated input, not with a physical one yet. If a button does the wrong thing, [open an issue](https://github.com/pdkomito/vicecrew-gta6/issues/new/choose).
- **Translations:** English and Brazilian Portuguese. In other languages the texts are in English, and the names of the places come from the game.

## Not working?

| Symptom | Check |
| --- | --- |
| The app is not on the phone | Look for `vicecrew: version` in `vise.log`. If it is missing, `vicecrew.asi` is not in `plugins`. |
| The app is not on the phone, and I have other mods with apps | The phone shows 16 apps at a time. Go down past the last row to see the next page. |
| A choice is locked | The line under it says why. Most of them need you inside the headquarters' territory. |
| Nobody around here wants to join | Try a street with more people. |
| My places are not on the map | Say so in an issue, with your `vise.log`. |
| Another window opens while I type the name | Another mod uses that letter. Homestead, for one, opens with **I**. Change the key in the settings of that mod. |

Still stuck? [Open an issue](https://github.com/pdkomito/vicecrew-gta6/issues/new/choose), say what you did and attach `vise.log`.

## Remove

To give up on one place: **Headquarters → Abandon the headquarters**, or **Abandon this place** in **Territories**, twice in a row. It goes back to how the game had it, with its people and its things. The gang keeps the cash, the stock and the crew, and can choose another headquarters.

To start over without removing the mod: **Headquarters → Disband the gang**, twice in a row.

To remove it, close the game and delete `plugins/vicecrew.asi`. Your saves still load.

## Contribute

Translations, fixes and ideas are welcome.

You need [Rust](https://www.rust-lang.org/tools/install) on Windows. There are no outside dependencies.

```powershell
cargo test --workspace
cargo build --release -p vicecrew
```

Copy `target/release/vicecrew.dll` to `plugins` as `vicecrew.asi`. The tests run the whole mod in a fake game, without GTA VI.

| Folder | What is in it |
| --- | --- |
| [`core`](core) | The gang, its rules, the save format and the screens. Nothing here knows the game. |
| [`core/lang`](core/lang) | The translations, one text file per language. [How to translate](core/lang/README.md). |
| [`plugin`](plugin) | The part that talks to the game through VISE. |

To look at the screens without the game: `cargo run --release -p vicecrew-core --example screens -- en` writes them to `preview/en`.

## Credits and license

- Made by [pdkomito](https://github.com/pdkomito). Code under the [MIT license](LICENSE).
- [VISE](https://github.com/letilav0/VISE) by letilav0: the loader (MIT).
- Vice Wars: the list of weapons and the numbers of a fight (MIT). ViceHook: see its text in [`licenses/`](licenses) (MIT).
- Fonts: Outfit, Barlow Condensed, Figtree, Passion One, Manrope, Sofia Sans Condensed and Noto Sans JP, KR, SC and TC (SIL Open Font License). Full texts in [`licenses/`](licenses).

A free fan project, not affiliated with Rockstar Games or Take-Two Interactive. The gang, its people and what they do are fiction.
