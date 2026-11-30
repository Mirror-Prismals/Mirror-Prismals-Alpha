"""Shared fixed image surface slots. Runtime material tag is 300 + slot.
Coordinate helpers never mutate source geometry.
"""
SLOTS = {'brass':0,'aluminium':1,'powdercoat':2,'rubber':3,'upholstery':4,'concrete':5,'plaster':6,'walnut':7,'ash':8,'clay':9,'paper':10,'ceramic':11,'glass':12,'ivory':13,'fur':14,'white':15}
METRES = {'brass':.25,'aluminium':.25,'powdercoat':.12,'rubber':.12,'upholstery':.18,'concrete':1.2,'plaster':1.2,'walnut':.55,'ash':.55,'clay':.25,'paper':.25,'ceramic':.18,'glass':.25,'ivory':.20,'fur':.18,'white':.25}

def family(name, default=None):
    n=name.lower()
    if any(x in n for x in ['lens','camera']) and any(x in n for x in ['rim','barrel']):return 'aluminium'
    if any(x in n for x in ['legend','ink','display','led','diode','indicator','lens','sensor','contact','aperture','pupil','jewel','gem','emissive']): return None
    if any(x in n for x in ['uphol','cushion','tweed','wine','fabric','cloth','piping','stitch']):return 'upholstery'
    if any(x in n for x in ['walnut']):return 'walnut'
    if any(x in n for x in ['ash ','ash_','timber','wood','shaft']):return 'ash'
    if any(x in n for x in ['brass','gold','copper']):return 'brass'
    if any(x in n for x in ['alumin','steel','titanium','chrome','silver','alloy','metal','screw','rivet','pin']):return 'aluminium'
    if any(x in n for x in ['rubber','polymer','silicone','grip','gasket','plastic','cable','boot','grommet']):return 'rubber'
    if any(x in n for x in ['clay','ochre','terracotta']):return 'clay'
    if any(x in n for x in ['paper','blueprint']):return 'paper'
    if any(x in n for x in ['concrete','cement']):return 'concrete'
    if any(x in n for x in ['plaster','mineral wall','limestone','stone']):return 'plaster'
    if any(x in n for x in ['ceramic','slate']):return 'ceramic'
    if any(x in n for x in ['glass','obsidian','optical']):return 'glass'
    if any(x in n for x in ['ivory','bone']):return 'ivory'
    if any(x in n for x in ['powder','graphite','black','dark','recess','charcoal']):return 'powdercoat'
    return default

def uv(position, normal, kind):
    axis=max(range(3),key=lambda i:abs(normal[i]));axes=[i for i in range(3) if i!=axis]
    period=METRES[kind]
    return [float(position[axes[0]])/period,float(position[axes[1]])/period]
