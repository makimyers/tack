# Where good assets come from

Check the licence of every asset and write it in the project README (name, author, link, licence).
Search with `curl` against the APIs below; do not guess file URLs.

| Need | Source | Licence | Notes |
|---|---|---|---|
| HDRI sky and lighting | Poly Haven: `curl -s 'https://api.polyhaven.com/assets?t=hdris'`, then `curl -s https://api.polyhaven.com/files/<id>` for the URLs | CC0 | Real light in seconds: the biggest single realism win for 3D. 1k or 2k is enough. |
| PBR textures (ground, wood, skin, fabric) | Poly Haven (`?t=textures`), ambientCG (`https://ambientcg.com/api/v2/full_json?type=Material&q=<word>`) | CC0 | Take colour, normal and roughness maps, not just colour. |
| Realistic 3D models | Sketchfab: `tack asset search "<subject> rigged" --thumbs shots/assets`, then `tack asset get <uid> --out assets/` (needs the owner's free API token, asked once); Poly Haven (`?t=models`); Smithsonian Open Access 3D (scans) | CC-BY / CC-BY-NC / CC0 | Sketchfab has the most realistic animals and characters, many rigged and animated. Check the licence fits (NC = not for sale; ND = no edits). If you cannot download one, say so and give the owner the link. |
| Stylised 3D models | Quaternius, Kenney, three.js `examples/models/gltf` | CC0 / MIT | Low-poly and flat colours: fine for a stylised ask, never for "realistic". |
| Human animation | Mixamo (needs the owner's Adobe login) | free use | Humanoids only. |
| glTF test models | Khronos `KhronosGroup/glTF-Sample-Assets` on GitHub | mixed, per model | Good for checking a loader, rarely the final asset. |
| Fonts | Google Fonts | OFL | |
| Sound | freesound.org (CC0 filter), Kenney audio | CC0 / CC-BY | |

When no asset reaches the bar:
- Say so in one line and name the best option you found, with the gap ("Quaternius horse: rigged,
  13 animations, but low-poly flat colours: about 4/10 for realistic").
- Offer the real fix (a Sketchfab model the owner downloads, a paid asset, a Blender sculpt), and still
  build the best version you can with what is here.
