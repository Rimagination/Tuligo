"""Freeze original design constraints and cameras before scoring any candidate."""
import sys
from tuligo import api
from tuligo.engine.camera import save,read
from study import root,cameras

def dimension(mesh,xyz,tol,source):
    return dict(id=mesh,kind='size',mesh=mesh,xyz_m=xyz,tol_m=tol,source=source)

def patch(name,box,minimum):
    return dict(id=name,box_xyxy=box,min_iou=minimum)

def edge(name,box,px):
    return dict(id=name,box_xyxy=box,edge='top',max_error_px=px)

def view(name,minimum,review,basis,regions):
    return dict(id=name,reference='design-v1/'+name,mask_review=review,camera_basis=basis,
                min_iou=minimum,regions=regions)

def feat(source,rules,*regions):
    return dict(source=source,rules=rules,regions=[r.split('/') for r in regions])

def grid(name,pattern,x,y,z,w,h,d,occupied,source):
    return dict(id=name,kind='grid',pattern=pattern,origin_m=[x,y,z],u_m=[w,0,0],
                v_m=[0,h,0],depth_m=[0,0,d],cells=[7,7],expected=occupied,source=source)

def planter():
    analysis=dict(proportions='P01 直径 240，高 205 毫米，最宽处在腹部中上。',
        assembly='卷口胎壁在下端与独立圈足相接，底部贯通。',profiles='肩部内收，腹部有纵向浅棱，圈足比盆身窄。',
        scale_basis='P01 正立面与 P02 俯视均横跨 285 毫米。',limits='原创设计，胎厚为名义值，釉色与釉斑为美术设计。')
    views=[view('elevation',.965,'卷口与足底边界完整，外轮廓内的棱纹不作为孔洞。','P01 对准半高，水平近似正投影。',[
        edge('lip',[170,52,598,112],5),patch('foot',[125,566,642,654],.91),
        patch('belly',[30,195,160,456],.945)]),
        view('plan',.96,'P02 中央留空，口沿与排水孔同心，背景无投影。','P02 从正上方偏 0.15 度观察。',[
        patch('hole',[320,320,448,448],.947),patch('arc',[256,26,512,151],.95)])]
    rules=[dimension('Porcelain',[.240,.240,.189],.001,'P01 肩腹与足顶高度 16 mm'),
           dimension('Footring',[.169,.169,.016],.002,'P01 露胎足，收口藏入釉面下缘'),
           grid('drain','Porcelain|Footring',-.007,-.007,-.003,.014,.014,.22,False,'P02 中央贯孔净空'),
           grid('bottom','Porcelain',.017,-.012,.001,.026,.024,.03,True,'P02 排水孔旁保留盆底')]
    features={'陶釉与卷口':feat('P01、P02 同一青釉卷边',['Porcelain'],'elevation/lip','plan/arc'),
              '纵棱与露胎圈足':feat('P01 立面',['Footring'],'elevation/foot','elevation/belly'),
              '排水孔':feat('P02 24 mm',['drain','bottom'],'plan/hole')}
    return analysis,views,rules,features

def sofa():
    analysis=dict(proportions='S01 宽 1920，高 865。S02 深 910，座高约 475 毫米。',
        assembly='四只斜腿托木底框。座包与靠背各两块，左右独立扶手，两只对比色靠枕。',profiles='圆肩、微后仰，沿软包外周包边并车线。',
        scale_basis='正面横跨 2200 毫米，右侧 1090 毫米，均瞄准 432 毫米高。',limits='软包为静态成型，内衬框架不作生产图。靠枕有搭接和透视变化。')
    views=[view('elevation',.94,'S01 双座、双靠与露出木框完整，保留底部悬空。','S01 前轴，低畸变长焦。',[
        edge('back',[275,40,467,144],9),patch('arm',[40,145,193,364],.88),
        patch('rail',[165,426,985,504],.94)]),
        view('profile',.90,'S02 脚与地缝清楚，靠枕与靠背上沿分开辨识。','S02 沿右侧 X 轴回望。',[
        patch('side',[39,137,638,420],.94),patch('rake',[430,25,630,188],.79)])]
    rules=[dimension('Plinth',[1.79,.832,.059],.006,'S01 木底座'),dimension('Rear',[1.464,None,.58],.009,'S02 后衬'),
           dimension('Deck',[1.50,.854,.091],.008,'S02 坐垫下层'),
           dict(id='legs',kind='count',pattern='(Left|Right)(Front|Rear)Leg',expected=4,source='S01/S02 前后斜脚')]
    for side,x in [('Left',-.634),('Right',.082)]:
        for end in ['Front','Rear']:
            rules.append(dimension(side+end+'Leg',[None,None,.153],.006,'S01/S02 木腿含嵌入底框的接头'))
        for piece,a,b,c in [('Seat',[.728,.695,.199],[.698,None,None],[.636,None,None]),
                            ('Arm',[.228,.904,.475],[None,.864,None],[None,.786,None]),
                            ('Back',[.723,None,None],[.693,None,None],[.631,None,None])]:
            rules.extend([dimension(side+piece,a,.010,'S01/S02 软包裁片设计外廓'),
                          dimension(side+piece+'Welt',b,.012,'包边在翻折弧面，含线径'),
                          dimension(side+piece+'Thread',c,.012,'车线在包边向内的软包表面')])
        rules.append(grid(side+'Support',side+'Seat',x,-.31,.22,.54,.39,.34,True,'S01 承坐区连续'))
    for piece,x,wx in [('ForestPillow',-.50,-.486),('StripePillow',.464,.456)]:
        for mesh,cx in [(piece,x),(piece+'Welt',wx)]:
            rules.append(dict(id=mesh,kind='position',mesh=mesh,xyz_m=[cx,None,None],
                              tol_m=.018,source='S01 配色靠枕及前缘包边水平中心，含摆角'))
    features={'双座与软包形变':feat('S01 双座与 S02 后仰',['LeftSeat','RightSeat','LeftBack','RightBack','LeftSupport','RightSupport'],'elevation/back','profile/rake'),
              '织物与靠枕':feat('S01 绿枕与浅条枕',['ForestPillow','StripePillow'],'profile/side'),
              '滚边与缝线':feat('座垫与扶手包边车线',['RightSeatWelt','RightSeatThread','RightArmThread'],'elevation/arm'),
              '木底框与斜脚':feat('S01/S02 木作',['Plinth','legs'],'elevation/rail')}
    return analysis,views,rules,features

def freeze(subject):
    ceramic=subject=='planter'
    home=root/subject
    analysis,views,rules,features=planter() if ceramic else sofa()
    aim='青绿釉纵棱花盆，保留卷口、排水和露胎足' if ceramic else '暖橘双人沙发，胡桃木底框、绿色和燕麦条纹靠枕'
    req='继续用花盆和沙发测试，直到达到 FILM 影视级建模和 Q4 影视级渲染的水平。两件都做写实产品摄影，近看陶釉、织物、缝线和软包形变。'
    brief=api.intent(request=req+('（花盆）' if ceramic else '（沙发）'),branch='concept',use='product',
        view='macro',style='photo',priority='quality',level='FILM',product=['model','still'],quality='Q4',
        focus=list(features),direction=aim)
    shots=cameras(subject)
    doc=api.produce(example='film-'+subject)
    doc['sources']['brief']['note']=aim+'。尺寸沿用原项目示例，作为设计值。'
    for v in views:
        doc['sources'][v['id']]=dict(origin='concept',file=v['reference']+'.png',note=v['camera_basis'])
    doc['still']=dict(width=2560,height=2240 if ceramic else 1760,spp=768,
                      crop=[476,442,1116,1018] if ceramic else [1396,812,2036,1324],shot=shots['hero'])
    photos=[dict(id='macro',width=1920,shot='macro.json',purpose='卷口和釉面微观反射' if ceramic else '右座滚边、车线、织纹与软包压痕'),
            dict(id='reverse',width=1536,shot='reverse.json',purpose='侧后方中性光检查接缝和背面完整度',neutral=True)]
    coverage=[dict(pattern='.*',require=['size'])] if ceramic else [
        dict(pattern='(?!ForestPillow|StripePillow).*',require=['size']),
        dict(pattern='(Forest|Stripe)Pillow(Welt)?',require=['position'])]
    plan=dict(intent='intent.json',analysis=analysis,views=views,features=features,photographs=photos,
              contract=dict(metres_per_unit=1,coverage=coverage,rules=rules))
    for name,obj in [('intent',brief),('task',doc),('plan',plan),('macro',shots['macro']),('reverse',shots['reverse'])]:
        path=home/(name+'.json')
        if path.exists():
            if read(path)!=obj:
                raise ValueError(f'Use a new study for changed {path}')
        else:
            save(path,obj)
    for check in [api.produce(home/'task.json',check=True),api.reconstruct(home/'plan.json',check=True,target='final')]:
        print(subject,check['blockers'])
        if check['blockers']:
            raise ValueError('Fix planning issues first')

if __name__=='__main__':
    for case in sys.argv[1:] or ['planter','sofa']:
        freeze(case)
