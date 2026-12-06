import { ComponentFixture, TestBed } from '@angular/core/testing';
import { NgbModalModule, NgbTooltipModule } from '@ng-bootstrap/ng-bootstrap';
import { MatMenuModule } from '@angular/material/menu';
import { ToastrModule } from 'ngx-toastr';

import { ChannelTileComponent } from './channel-tile.component';
import '../testing/tauri-stub';

describe('ChannelTileComponent', () => {
  let component: ChannelTileComponent;
  let fixture: ComponentFixture<ChannelTileComponent>;

  beforeEach(async () => {
    await TestBed.configureTestingModule({
      imports: [
        NgbModalModule,
        NgbTooltipModule,
        MatMenuModule,
        // MemoryService/ErrorService dépendent de ToastrService et NgbModal.
        ToastrModule.forRoot(),
      ],
      declarations: [ChannelTileComponent],
    })
      .compileComponents();

    fixture = TestBed.createComponent(ChannelTileComponent);
    component = fixture.componentInstance;
    // ngAfterViewInit consulte channel.id (getExistingDownload) : un canal
    // minimal est nécessaire au rendu.
    component.channel = { id: 1, name: 'Chaîne de test' };
    fixture.detectChanges();
  });

  it('should create', () => {
    expect(component).toBeTruthy();
  });

  it('should expose its focus id as tile-{id}', () => {
    component.id = 3;
    fixture.detectChanges();
    const compiled = fixture.nativeElement as HTMLElement;
    expect(compiled.querySelector('#tile-3')).toBeTruthy();
  });
});
