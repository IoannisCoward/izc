"""Draw bench/plots/*.svg, the chart in the README, from the output of izc_benchmark in bench/silesia.csv."""
import csv, matplotlib
from pathlib import Path
matplotlib.use('svg')
import matplotlib.pyplot as plt

here = Path(__file__).parent; (here / 'plots').mkdir(exist_ok=True)
data = {}  # codec -> level -> ratio, compression MB/s, decompression GB/s
for row in csv.reader(line for line in open(here / 'silesia.csv') if line[0] != '#'):
    if ':' in row[0]: codec, level = row[0].split(':'); codec += '+' * (codec == 'misa77' and int(level) > 6); data.setdefault(codec, {})[int(level)] = float(row[1]), float(row[2]), float(row[3]) / 1000

names = {'izc': 'IZC', 'izcl': 'IZC + light entropy', 'izch': 'IZC + entropy', 'zstd': 'Zstandard', 'lz4': 'LZ4', 'zxc': 'ZXC', 'misa77': 'misa77', 'misa77+': 'misa77 + entropy', 'brotli': 'Brotli'}
shapes = {'zstd': 's', 'lz4': '^', 'zxc': 'D', 'misa77': 'v', 'misa77+': 'v', 'brotli': 'X'}  # For those who cannot tell the colors apart.
themes = {'light': dict(surface='#ffffff', ink='#191919', soft='#666666', grid='#e7e7e7', axis='#c2c2c2', brotli='#9a9a9a', izc='#38a5f8', izcl='#1c68d2', izch='#0a2c70', zstd='#f47230', lz4='#00b894', zxc='#c2378f', misa77='#8a6d00'),
          'dark': dict(surface='#0d1117', ink='#efefef', soft='#9c9c9c', grid='#24292f', axis='#474747', brotli='#7d8590', izc='#a6d8ff', izcl='#4a9df5', izch='#2a62d0', zstd='#e76624', lz4='#00a888', zxc='#c2378f', misa77='#e0b100')}
for c in themes.values(): c['misa77+'] = c['misa77']
plt.rcParams.update({'font.family': ['Open Sans', 'DejaVu Sans'], 'font.size': 12, 'svg.hashsalt': 'izc'})

def style(ax, c):
    ax.set_facecolor(c['surface']); ax.grid(color=c['grid'], lw=1); ax.set_axisbelow(True); ax.tick_params(colors=c['soft'], length=0, pad=6)
    for side, spine in ax.spines.items(): spine.set_visible(side == 'bottom'); spine.set_color(c['axis'])

# Ratio against the speed in one column. Lines join levels in order.
def draw(ax, c, column, title, axis, ticks, limits, scale):
    style(ax, c); ax.set_xscale(scale); ax.minorticks_off()
    for codec in reversed(names): ax.plot(*zip(*[(x[column], x[0]) for _, x in sorted(data[codec].items())]), zorder=3, **look(codec, c))
    ax.set_xticks(ticks, [f'{t:,}' for t in ticks]); ax.set_xlim(limits); ax.set_ylim(1.35, 4.3); ax.set_yticks([1.5, 2, 2.5, 3, 3.5, 4])
    ax.set_xlabel(axis, color=c['soft'], labelpad=8); ax.set_ylabel('Compression ratio', color=c['soft'], labelpad=8); ax.set_title(title, color=c['ink'], fontsize=15, fontweight='bold', loc='left', x=-.07, pad=14)

def look(codec, c):
    fill, edge = (c['surface'], c[codec]) if codec == 'misa77+' else (c[codec], c['surface'])
    return dict(color=c[codec], lw=2, solid_capstyle='round', marker=shapes.get(codec, 'o'), ms=7.5, mfc=fill, mec=edge)

for theme, c in themes.items():
    fig, (top, bottom) = plt.subplots(2, figsize=(9, 11), facecolor=c['surface']); fig.subplots_adjust(left=.075, right=.985, top=.963, bottom=.082, hspace=.46)
    draw(top, c, 2, 'Ratio against decompression speed', 'Decompression, GB/s', range(0, 21, 2), (0, 20.5), 'linear')
    draw(bottom, c, 1, 'Ratio against compression speed', 'Compression, MB/s (log scale)', [5, 10, 20, 50, 100, 200, 500, 1000, 2000], (3.2, 3000), 'log')
    # Both share the legend between them.
    for y, some in (.528, list(names)[:3]), (.503, list(names)[3:]):
        fig.add_artist(fig.legend([plt.Line2D([], [], **look(k, c)) for k in some], [names[k] for k in some], loc='center', bbox_to_anchor=(.53, y), ncols=len(some), frameon=False, labelcolor=c['ink'], handlelength=1.6, columnspacing=1.8, prop={'weight': 'bold' if 'izc' in some else 'normal', 'size': 12}))
    fig.text(.53, .008, 'Silesia, one core of a Ryzen 9 9950X. Up and to the right is better. Each marker is a level.', color=c['soft'], fontsize=10.5, ha='center')
    fig.savefig(here / 'plots' / f'ratio-{theme}.svg', facecolor=c['surface'], metadata={'Date': None}); plt.close(fig)
